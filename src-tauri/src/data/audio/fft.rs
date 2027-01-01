//! 自写 radix-2 FFT + 频谱分桶（纯函数）。

use std::sync::OnceLock;

/// 窗口长度（2 的幂；46ms @44.1kHz）。
pub(crate) const FFT_N: usize = 2048;
/// 频谱段数。
pub(crate) const BARS: usize = 32;

const F_MIN: f32 = 40.0;
const F_MAX: f32 = 16000.0;
const DB_CEIL: f32 = 58.0;
const LEVEL_GAIN: f32 = 2.4;

/// 对时域样本做「hanning 窗 → FFT → 幅度谱」（长度 `FFT_N/2 + 1`；不足补零）。
pub(crate) fn magnitudes(samples: &[f32]) -> Vec<f32> {
    let hann = hann_window();
    let mut re = vec![0.0f32; FFT_N];
    let mut im = vec![0.0f32; FFT_N];
    for (i, sample) in samples.iter().take(FFT_N).enumerate() {
        re[i] = sample * hann[i];
    }
    fft_in_place(&mut re, &mut im);
    re[..=FFT_N / 2]
        .iter()
        .zip(&im[..=FFT_N / 2])
        .map(|(real, imag)| (real * real + imag * imag).sqrt())
        .collect()
}

/// 幅度谱 → 32 段 0..1：每段取谱峰 → dB → 归一化（clip 到 0..1）。
pub(crate) fn bars(mags: &[f32], rate: u32) -> [f32; BARS] {
    let edges = band_edges(rate);
    let bin_hz = rate as f32 / FFT_N as f32;
    let mut out = [0.0f32; BARS];
    for (i, out_value) in out.iter_mut().enumerate() {
        let lo = (edges[i] / bin_hz).ceil() as usize;
        let hi = (edges[i + 1] / bin_hz).floor() as usize;
        let peak = if hi > lo {
            mags[lo.min(mags.len() - 1)..=hi.min(mags.len() - 1)]
                .iter()
                .fold(0.0f32, |max, value| max.max(*value))
        } else {
            mags[lo.min(mags.len() - 1)]
        };
        let db = 20.0 * (peak + 1e-12).log10();
        *out_value = (db / DB_CEIL).clamp(0.0, 1.0);
    }
    out
}

/// 总电平：平均段能量 × 增益（clip 0..1）。
pub(crate) fn level(bars: &[f32; BARS]) -> f32 {
    let mean = bars.iter().sum::<f32>() / BARS as f32;
    (mean * LEVEL_GAIN).clamp(0.0, 1.0)
}

/// 频率段边界（等比；末段不超过奈奎斯特的 95%），返回 `BARS + 1` 个边界。
pub(crate) fn band_edges(rate: u32) -> Vec<f32> {
    let top = F_MAX.min(rate as f32 / 2.0 * 0.95).max(F_MIN * 1.2);
    let ratio = (top / F_MIN).powf(1.0 / BARS as f32);
    (0..=BARS).map(|i| F_MIN * ratio.powi(i as i32)).collect()
}

fn hann_window() -> &'static [f32] {
    static HANN: OnceLock<Vec<f32>> = OnceLock::new();
    HANN.get_or_init(|| {
        (0..FFT_N)
            .map(|i| {
                let x = std::f32::consts::TAU * i as f32 / (FFT_N - 1) as f32;
                0.5 * (1.0 - x.cos())
            })
            .collect()
    })
}

/// 迭代 radix-2 Cooley–Tukey（原地；twiddle 预计算）。
fn fft_in_place(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    debug_assert_eq!(n, FFT_N, "twiddle 表按 FFT_N 预计算");
    let twiddle = twiddles();

    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len / 2;
        let step = n / len;
        let mut base = 0usize;
        while base < n {
            for k in 0..half {
                let (wr, wi) = twiddle[k * step];
                let a = base + k;
                let b = a + half;
                let (vr, vi) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                let (ur, ui) = (re[a], im[a]);
                re[a] = ur + vr;
                im[a] = ui + vi;
                re[b] = ur - vr;
                im[b] = ui - vi;
            }
            base += len;
        }
        len <<= 1;
    }
}

fn twiddles() -> &'static [(f32, f32)] {
    static TWIDDLE: OnceLock<Vec<(f32, f32)>> = OnceLock::new();
    TWIDDLE.get_or_init(|| {
        (0..FFT_N / 2)
            .map(|k| {
                let ang = -std::f32::consts::TAU * k as f32 / FFT_N as f32;
                (ang.cos(), ang.sin())
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (std::f32::consts::TAU * freq * i as f32 / rate).sin())
            .collect()
    }

    #[test]
    fn fft_peaks_at_expected_bin() {
        let mags = magnitudes(&sine(1000.0, 48000.0, FFT_N));
        let peak = mags
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .unwrap()
            .0;
        assert!(
            (42..=43).contains(&peak),
            "谱峰应在 42/43 附近，实测 {peak}"
        );
    }

    #[test]
    fn bars_stay_in_range_and_peak_at_right_band() {
        let mags = magnitudes(&sine(1000.0, 48000.0, FFT_N));
        let bars = bars(&mags, 48000);
        assert!(bars.iter().all(|b| (0.0..=1.0).contains(b)), "必须在 0..1");
        let top = bars
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .unwrap()
            .0;
        assert!((15..=19).contains(&top), "1kHz 应落在中频段，实测 {top}");
        assert!(level(&bars) > 0.0, "满幅信号电平应大于零");
    }

    #[test]
    fn band_edges_are_monotonic_and_bounded() {
        for rate in [44100u32, 48000] {
            let edges = band_edges(rate);
            assert_eq!(edges.len(), BARS + 1);
            assert!((edges[0] - F_MIN).abs() < 0.01);
            assert!(edges.windows(2).all(|w| w[1] > w[0]), "必须严格递增");
            let top = F_MAX.min(rate as f32 / 2.0 * 0.95);
            assert!((edges[BARS] - top).abs() < 1.0, "末段应贴奈奎斯特上限");
        }
    }

    #[test]
    fn silence_gives_zero_bars() {
        let mags = magnitudes(&vec![0.0f32; FFT_N]);
        let bars = bars(&mags, 48000);
        assert!(bars.iter().all(|b| *b < 0.01), "静音应接近全零：{bars:?}");
        assert_eq!(level(&bars), 0.0);
    }
}
