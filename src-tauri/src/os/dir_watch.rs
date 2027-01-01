//! 目录变更监听原语（OS 接口层）：ReadDirectoryChangesW 封装。
//!
//! 每次 `spawn` 启动一条命名线程，阻塞等待目录通知；变更路径批量回调给上层。
//! `spawn` 等监听线程发出第一次目录读请求后才返回，返回即已就绪。
//! 取消通过共享退出标志 + 100ms 轮询；目录失效等错误以一次空路径列表通知后退出。

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    ReadDirectoryChangesW,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::core::PCWSTR;

/// 监听一个目录；`recursive` 为 true 时包含子目录。回调在监听线程执行。
pub(crate) fn spawn(
    dir: &Path,
    recursive: bool,
    stop: Arc<AtomicBool>,
    on_change: impl Fn(Vec<String>) + Send + 'static,
) -> std::io::Result<JoinHandle<()>> {
    let wide: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OVERLAPPED.0),
            None,
        )
    }
    .map_err(|err| std::io::Error::from_raw_os_error(err.code().0))?;
    let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }
        .map_err(|err| std::io::Error::from_raw_os_error(err.code().0))?;
    let handle_addr = handle.0 as isize;
    let event_addr = event.0 as isize;
    let (ready_tx, ready_rx) = mpsc::sync_channel::<std::io::Result<()>>(1);
    let spawned = std::thread::Builder::new()
        .name("dir.watch".to_string())
        .spawn(move || {
            let handle = HANDLE(handle_addr as *mut c_void);
            let event = HANDLE(event_addr as *mut c_void);
            watch_loop(handle, event, recursive, stop, on_change, ready_tx);
        });
    let joiner = match spawned {
        Ok(joiner) => joiner,
        Err(err) => {
            unsafe {
                let _ = CloseHandle(event);
                let _ = CloseHandle(handle);
            }
            return Err(err);
        }
    };
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(joiner),
        Ok(Err(err)) => {
            let _ = joiner.join();
            Err(err)
        }
        Err(_) => {
            let _ = joiner.join();
            Err(std::io::Error::other(
                "directory watcher exited before becoming ready",
            ))
        }
    }
}

fn watch_loop(
    handle: HANDLE,
    event: HANDLE,
    recursive: bool,
    stop: Arc<AtomicBool>,
    on_change: impl Fn(Vec<String>),
    ready: mpsc::SyncSender<std::io::Result<()>>,
) {
    let mut ready = Some(ready);
    let mut buffer = vec![0u8; 16 * 1024];
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let mut overlapped = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        let issued = unsafe {
            ReadDirectoryChangesW(
                handle,
                buffer.as_mut_ptr() as *mut c_void,
                buffer.len() as u32,
                recursive,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
                None,
                Some(&mut overlapped),
                None,
            )
        };
        if let Err(err) = issued {
            if let Some(ready) = ready.take() {
                let io_err = std::io::Error::from_raw_os_error(err.code().0);
                let _ = ready.send(Err(io_err));
            } else if !stop.load(Ordering::Relaxed) {
                on_change(Vec::new());
            }
            break;
        }
        if let Some(ready) = ready.take() {
            let _ = ready.send(Ok(()));
        }
        let mut cancelled = false;
        loop {
            let waited = unsafe { WaitForSingleObject(event, 100) };
            if waited == WAIT_OBJECT_0 {
                break;
            }
            if waited == WAIT_TIMEOUT && stop.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
        }
        if cancelled {
            unsafe {
                let _ = CancelIoEx(handle, Some(&overlapped));
                let _ = WaitForSingleObject(event, 1000);
            }
            break;
        }
        let mut transferred = 0u32;
        let result = unsafe { GetOverlappedResult(handle, &overlapped, &mut transferred, false) };
        let _ = unsafe { ResetEvent(event) };
        if result.is_err() {
            if !stop.load(Ordering::Relaxed) {
                on_change(Vec::new());
            }
            break;
        }
        let names = parse_notifications(&buffer[..transferred as usize]);
        on_change(names);
    }
    unsafe {
        let _ = CloseHandle(event);
        let _ = CloseHandle(handle);
    }
}

/// 解析 `FILE_NOTIFY_INFORMATION` 记录链为相对路径列表。
pub(crate) fn parse_notifications(buffer: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let mut offset = 0usize;
    while offset + std::mem::size_of::<u32>() * 3 <= buffer.len() {
        let info = unsafe { &*(buffer.as_ptr().add(offset) as *const FILE_NOTIFY_INFORMATION) };
        let name_bytes = info.FileNameLength as usize;
        let name_units = name_bytes / 2;
        if name_units > 0 {
            let ptr = std::ptr::addr_of!(info.FileName) as *const u16;
            let units = unsafe { std::slice::from_raw_parts(ptr, name_units) };
            names.push(String::from_utf16_lossy(units));
        }
        if info.NextEntryOffset == 0 {
            break;
        }
        offset += info.NextEntryOffset as usize;
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::mpsc;
    use std::time::Duration;
    use std::time::Instant;

    fn scratch_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "canvaslet-dirwatch-test-{}-{tag}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn watcher_reports_create_write_rename_delete() {
        let dir = scratch_dir("events");
        let (tx, rx) = mpsc::channel::<Vec<String>>();
        let stop = Arc::new(AtomicBool::new(false));
        let handle = spawn(&dir, false, stop.clone(), move |names| {
            let _ = tx.send(names);
        })
        .expect("spawn watcher");
        let mut seen: Vec<String> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(3);
        let target = dir.join("a.txt");
        fs::write(&target, "one").expect("create");
        while seen.iter().all(|name| !name.contains("a.txt")) && Instant::now() < deadline {
            if let Ok(names) = rx.recv_timeout(Duration::from_millis(200)) {
                seen.extend(names);
            }
        }
        assert!(seen.iter().any(|name| name.contains("a.txt")), "{seen:?}");

        fs::write(&target, "two-longer").expect("truncate+write");
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut wrote = false;
        while !wrote && Instant::now() < deadline {
            if let Ok(names) = rx.recv_timeout(Duration::from_millis(200)) {
                wrote = names.iter().any(|name| name.contains("a.txt"));
            }
        }
        assert!(wrote, "修改应触发通知");

        let tmp = dir.join("a.txt.tmp");
        fs::write(&tmp, "atomic").expect("write tmp");
        fs::rename(&tmp, &target).expect("atomic rename");
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut renamed = false;
        while !renamed && Instant::now() < deadline {
            if let Ok(names) = rx.recv_timeout(Duration::from_millis(200)) {
                renamed = names.iter().any(|name| name.contains("a.txt"));
            }
        }
        assert!(renamed, "原子重命名应触发通知");

        fs::remove_file(&target).expect("delete");
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut deleted = false;
        while !deleted && Instant::now() < deadline {
            if let Ok(names) = rx.recv_timeout(Duration::from_millis(200)) {
                deleted = names.iter().any(|name| name.contains("a.txt"));
            }
        }
        assert!(deleted, "删除应触发通知");

        stop.store(true, Ordering::SeqCst);
        let _ = handle.join();
        let _ = fs::remove_dir_all(&dir);
    }
}
