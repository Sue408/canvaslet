//! WASAPI loopback 原语（OS 接口层）：开流 / 拉包 / 默认设备查询。
//!
//! 只返回原始采样与错误，不做 FFT、节奏或静音判定（归 data/audio）。

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};

/// `WAVE_FORMAT_IEEE_FLOAT`。
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
/// `WAVE_FORMAT_EXTENSIBLE`。
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
/// `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT` = {00000003-0000-0010-8000-00AA00389B71}。
const SUBTYPE_IEEE_FLOAT: windows::core::GUID =
    windows::core::GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

/// 一条打开的 loopback 流。`Drop` 即停流释放。
pub(crate) struct Loopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    pub(crate) rate: u32,
    pub(crate) channels: u16,
    /// 打开时的默认输出设备 ID（上层定期与当前默认设备比对）。
    pub(crate) device_id: String,
}

// SAFETY: WASAPI 接口是 free-threaded；本工程只在持锁下使用。
unsafe impl Send for Loopback {}

impl Loopback {
    /// 打开默认渲染端点的共享模式 loopback 流（32-bit float 混音格式）。
    pub(crate) fn open() -> Result<Self, String> {
        unsafe { open_inner() }
    }

    /// 拉空当前全部可用包，按包降混单声道后经 `push` 送出。返回新帧数。
    /// 静音包送出等长零样本——时间轴保持连续。
    pub(crate) fn drain(&self, mut push: impl FnMut(&[f32])) -> Result<u32, String> {
        let mut total = 0u32;
        loop {
            let packet = unsafe { self.capture.GetNextPacketSize() }
                .map_err(|err| format!("GetNextPacketSize failed: {err}"))?;
            if packet == 0 {
                break;
            }
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            unsafe {
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
            }
            .map_err(|err| format!("GetBuffer failed: {err}"))?;
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            let channels = self.channels as usize;
            let mut mono: Vec<f32> = Vec::with_capacity(frames as usize);
            if !silent && !data.is_null() && channels > 0 {
                let samples = unsafe {
                    std::slice::from_raw_parts(data as *const f32, frames as usize * channels)
                };
                if channels == 1 {
                    mono.extend_from_slice(samples);
                } else {
                    mono.extend(
                        samples
                            .chunks_exact(channels)
                            .map(|frame| frame.iter().sum::<f32>() / channels as f32),
                    );
                }
            } else {
                mono.resize(frames as usize, 0.0);
            }
            unsafe { self.capture.ReleaseBuffer(frames) }
                .map_err(|err| format!("ReleaseBuffer failed: {err}"))?;
            push(&mono);
            total = total.saturating_add(frames);
        }
        Ok(total)
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

/// 当前默认渲染端点的设备 ID（设备切换跟踪）。
pub(crate) fn default_render_device_id() -> Result<String, String> {
    unsafe {
        ensure_com();
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|err| format!("audio enumerator unavailable: {err}"))?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|err| format!("default render endpoint unavailable: {err}"))?;
        device_id_of(&device)
    }
}

unsafe fn ensure_com() {
    // 幂等；调用线程已初始化（含模式冲突）也无妨。
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

unsafe fn open_inner() -> Result<Loopback, String> {
    unsafe { ensure_com() };
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|err| format!("audio enumerator unavailable: {err}"))?;
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(|err| format!("default render endpoint unavailable: {err}"))?;
    let device_id = unsafe { device_id_of(&device)? };
    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|err| format!("IAudioClient unavailable: {err}"))?;
    let mix =
        unsafe { client.GetMixFormat() }.map_err(|err| format!("GetMixFormat failed: {err}"))?;
    let fmt = unsafe { *mix };
    if !unsafe { is_float_format(mix) } {
        unsafe { CoTaskMemFree(Some(mix as *const c_void)) };
        let tag = fmt.wFormatTag;
        let bits = fmt.wBitsPerSample;
        return Err(format!(
            "unsupported mix format (tag=0x{tag:04X}, bits={bits}); 32-bit float required"
        ));
    }
    let rate = fmt.nSamplesPerSec;
    let channels = fmt.nChannels;
    let init = unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            0,
            0,
            mix,
            None,
        )
    };
    unsafe { CoTaskMemFree(Some(mix as *const c_void)) };
    init.map_err(|err| format!("loopback initialize failed: {err}"))?;
    let capture: IAudioCaptureClient = unsafe { client.GetService() }
        .map_err(|err| format!("IAudioCaptureClient unavailable: {err}"))?;
    unsafe { client.Start() }.map_err(|err| format!("audio stream start failed: {err}"))?;
    Ok(Loopback {
        client,
        capture,
        rate,
        channels,
        device_id,
    })
}

unsafe fn device_id_of(device: &IMMDevice) -> Result<String, String> {
    let pw = unsafe { device.GetId() }.map_err(|err| format!("GetId failed: {err}"))?;
    let id = unsafe { pw.to_string() }.map_err(|err| format!("GetId decode failed: {err}"));
    unsafe { CoTaskMemFree(Some(pw.0 as *const c_void)) };
    id
}

unsafe fn is_float_format(mix: *const WAVEFORMATEX) -> bool {
    let fmt = unsafe { *mix };
    let tag = fmt.wFormatTag;
    let bits = fmt.wBitsPerSample;
    let cb = fmt.cbSize;
    if bits != 32 {
        return false;
    }
    match tag {
        WAVE_FORMAT_IEEE_FLOAT => true,
        WAVE_FORMAT_EXTENSIBLE => {
            let ext_extra = size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>();
            if (cb as usize) < ext_extra {
                return false;
            }
            let ext = unsafe { &*(mix as *const WAVEFORMATEXTENSIBLE) };
            let sub = unsafe { std::ptr::read_unaligned(std::ptr::addr_of!(ext.SubFormat)) };
            sub == SUBTYPE_IEEE_FLOAT
        }
        _ => false,
    }
}
