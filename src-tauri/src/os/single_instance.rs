//! 单实例原语（OS 接口层）：命名互斥量判定主 / 次实例，命名事件通知主实例打开控制台。

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows::core::PCWSTR;

pub(crate) const MUTEX_NAME: &str = r"Local\io.github.sue408.canvaslet";
pub(crate) const EVENT_NAME: &str = r"Local\io.github.sue408.canvaslet.open-console";

const SIGNAL_RETRY: Duration = Duration::from_secs(1);
const SIGNAL_RETRY_INTERVAL: Duration = Duration::from_millis(50);

pub(crate) enum Role {
    Primary(PrimaryInstance),
    Secondary,
}

/// 主实例持有的命名对象句柄；随监听线程存活，线程退出时释放。
pub(crate) struct PrimaryInstance {
    mutex: isize,
    event: isize,
}

impl PrimaryInstance {
    pub(crate) fn start_listener(
        self,
        stop: Arc<AtomicBool>,
        on_open: impl Fn() + Send + 'static,
    ) -> std::io::Result<JoinHandle<()>> {
        std::thread::Builder::new()
            .name("single.instance".to_string())
            .spawn(move || listener_loop(self, stop, on_open))
    }

    fn event_handle(&self) -> HANDLE {
        HANDLE(self.event as *mut c_void)
    }
}

impl Drop for PrimaryInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(HANDLE(self.mutex as *mut c_void));
            let _ = CloseHandle(self.event_handle());
        }
    }
}

fn wide_null(name: &str) -> Vec<u16> {
    name.encode_utf16().chain(std::iter::once(0)).collect()
}

fn signal_primary(event_name: &str) {
    let wide = wide_null(event_name);
    let deadline = Instant::now() + SIGNAL_RETRY;
    loop {
        match unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(wide.as_ptr())) } {
            Ok(event) => {
                unsafe {
                    let _ = SetEvent(event);
                    let _ = CloseHandle(event);
                }
                return;
            }
            Err(_) if Instant::now() < deadline => {
                std::thread::sleep(SIGNAL_RETRY_INTERVAL);
            }
            Err(_) => return,
        }
    }
}

fn acquire_named(mutex_name: &str, event_name: &str) -> Role {
    let mutex_wide = wide_null(mutex_name);
    let Ok(mutex) = (unsafe { CreateMutexW(None, false, PCWSTR(mutex_wide.as_ptr())) }) else {
        return Role::Secondary;
    };
    let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if already_exists {
        unsafe {
            let _ = CloseHandle(mutex);
        }
        signal_primary(event_name);
        return Role::Secondary;
    }
    let event_wide = wide_null(event_name);
    match unsafe { CreateEventW(None, false, false, PCWSTR(event_wide.as_ptr())) } {
        Ok(event) => Role::Primary(PrimaryInstance {
            mutex: mutex.0 as isize,
            event: event.0 as isize,
        }),
        Err(_) => {
            unsafe {
                let _ = CloseHandle(mutex);
            }
            Role::Secondary
        }
    }
}

fn listener_loop(primary: PrimaryInstance, stop: Arc<AtomicBool>, on_open: impl Fn()) {
    let event = primary.event_handle();
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let waited = unsafe { WaitForSingleObject(event, 100) };
        if waited == WAIT_OBJECT_0 {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            on_open();
        } else if waited != WAIT_TIMEOUT {
            break;
        }
    }
    drop(primary);
}

/// 判定当前进程是主实例还是二次启动的次实例。
pub(crate) fn acquire() -> Role {
    acquire_named(MUTEX_NAME, EVENT_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_names(tag: &str) -> (String, String) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        let suffix = format!("{}-{tag}-{nanos}", std::process::id());
        (
            format!(r"Local\canvaslet-test-mutex-{suffix}"),
            format!(r"Local\canvaslet-test-event-{suffix}"),
        )
    }

    #[test]
    fn primary_and_secondary_roles_signal_event_and_release() {
        let (mutex, event) = unique_names("roles");
        let Role::Primary(primary) = acquire_named(&mutex, &event) else {
            panic!("首次获取应为 Primary");
        };
        assert!(
            matches!(acquire_named(&mutex, &event), Role::Secondary),
            "同名互斥量存在时应为 Secondary"
        );
        let primary_event = primary.event_handle();
        assert_eq!(
            unsafe { WaitForSingleObject(primary_event, 0) },
            WAIT_OBJECT_0,
            "二次启动应置位事件"
        );
        assert_eq!(
            unsafe { WaitForSingleObject(primary_event, 0) },
            WAIT_TIMEOUT,
            "自动复位事件消费后应复位"
        );

        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let listener = primary
            .start_listener(Arc::clone(&stop), move || {
                let _ = tx.send(());
            })
            .expect("启动监听线程");
        assert!(matches!(acquire_named(&mutex, &event), Role::Secondary));
        rx.recv_timeout(Duration::from_secs(2))
            .expect("监听线程应收到事件并回调");
        stop.store(true, Ordering::SeqCst);
        listener.join().expect("监听线程应退出");

        let Role::Primary(again) = acquire_named(&mutex, &event) else {
            panic!("句柄释放后应可重新成为 Primary");
        };
        drop(again);
    }

    #[test]
    fn secondary_without_event_still_returns_after_retry() {
        let (mutex, event) = unique_names("missing-event");
        let mutex_wide = wide_null(&mutex);
        let held = unsafe { CreateMutexW(None, false, PCWSTR(mutex_wide.as_ptr())) }
            .expect("创建命名互斥量");
        let started = Instant::now();
        assert!(matches!(acquire_named(&mutex, &event), Role::Secondary));
        assert!(started.elapsed() >= Duration::from_millis(900));
        unsafe {
            let _ = CloseHandle(held);
        }
    }
}
