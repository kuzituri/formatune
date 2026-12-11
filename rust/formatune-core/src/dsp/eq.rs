use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

pub const EQ_BAND_COUNT: usize = 10;
pub const EQ_FREQUENCIES_HZ: [f64; EQ_BAND_COUNT] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
pub const EQ_MIN_DB: f32 = -12.0;
pub const EQ_MAX_DB: f32 = 12.0;
pub const EQ_DEFAULT_Q: f64 = 1.414;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_eq_gains_db")]
    pub gains_db: [f32; EQ_BAND_COUNT],
}

pub fn default_eq_gains_db() -> [f32; EQ_BAND_COUNT] {
    [0.0; EQ_BAND_COUNT]
}

impl Default for EqConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            gains_db: default_eq_gains_db(),
        }
    }
}

impl EqConfig {
    pub fn normalized(mut self) -> Self {
        for g in &mut self.gains_db {
            if !g.is_finite() {
                *g = 0.0;
            } else {
                *g = g.clamp(EQ_MIN_DB, EQ_MAX_DB);
            }
        }
        self
    }

    pub fn is_flat(&self) -> bool {
        self.gains_db.iter().all(|&g| g.abs() < 0.005)
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct BiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct BiquadState {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl BiquadState {
    #[inline]
    fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }

    #[inline]
    fn process(&mut self, sample: f64, c: &BiquadCoeffs) -> f64 {
        let y = c.b0 * sample + c.b1 * self.x1 + c.b2 * self.x2 - c.a1 * self.y1 - c.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = sample;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// 10-band stereo peaking graphic equalizer (32 Hz .. 16 kHz) using Audio EQ Cookbook
/// biquad filters with stable gain-domain smoothing.
#[derive(Debug, Clone)]
pub struct GraphicEq10 {
    sample_rate: u32,
    enabled: bool,
    target_gains_db: [f64; EQ_BAND_COUNT],
    current_gains_db: [f64; EQ_BAND_COUNT],
    coeffs: [BiquadCoeffs; EQ_BAND_COUNT],
    state_l: [BiquadState; EQ_BAND_COUNT],
    state_r: [BiquadState; EQ_BAND_COUNT],
}

impl GraphicEq10 {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8000);
        let mut eq = Self {
            sample_rate: sr,
            enabled: false,
            target_gains_db: [0.0; EQ_BAND_COUNT],
            current_gains_db: [0.0; EQ_BAND_COUNT],
            coeffs: [BiquadCoeffs::default(); EQ_BAND_COUNT],
            state_l: [BiquadState::default(); EQ_BAND_COUNT],
            state_r: [BiquadState::default(); EQ_BAND_COUNT],
        };
        eq.recompute_all_coeffs();
        eq
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let sr = sample_rate.max(8000);
        if self.sample_rate != sr {
            self.sample_rate = sr;
            self.recompute_all_coeffs();
            self.reset_states();
        }
    }

    pub fn reset_states(&mut self) {
        for s in &mut self.state_l {
            s.reset();
        }
        for s in &mut self.state_r {
            s.reset();
        }
    }

    pub fn set_config(&mut self, config: EqConfig) {
        let cfg = config.normalized();
        let was_enabled = self.enabled;
        self.enabled = cfg.enabled;
        for i in 0..EQ_BAND_COUNT {
            self.target_gains_db[i] = cfg.gains_db[i] as f64;
        }
        if !was_enabled && self.enabled {
            self.current_gains_db = self.target_gains_db;
            self.recompute_all_coeffs();
            self.reset_states();
        }
    }

    fn compute_peaking_coeffs(sample_rate: u32, freq_hz: f64, gain_db: f64, q: f64) -> BiquadCoeffs {
        let nyquist = (sample_rate as f64) * 0.5;
        if freq_hz >= nyquist * 0.96 || gain_db.abs() < 0.001 {
            return BiquadCoeffs {
                b0: 1.0,
                b1: 0.0,
                b2: 0.0,
                a1: 0.0,
                a2: 0.0,
            };
        }

        // Audio EQ Cookbook peaking EQ formula
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq_hz / (sample_rate as f64);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q.max(0.1));

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        BiquadCoeffs {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    fn recompute_all_coeffs(&mut self) {
        for i in 0..EQ_BAND_COUNT {
            self.coeffs[i] = Self::compute_peaking_coeffs(
                self.sample_rate,
                EQ_FREQUENCIES_HZ[i],
                self.current_gains_db[i],
                EQ_DEFAULT_Q,
            );
        }
    }

    /// Processes interleaved stereo `i16` samples in-place.
    pub fn process_in_place(&mut self, pcm: &mut [i16]) {
        if !self.enabled {
            return;
        }
        let frames = pcm.len() / 2;
        if frames == 0 {
            return;
        }

        // Smooth gain changes in dB-domain so filter poles always stay stable at center frequency
        let smooth = 0.35_f64;
        for i in 0..EQ_BAND_COUNT {
            let diff = self.target_gains_db[i] - self.current_gains_db[i];
            if diff.abs() > 1e-4 {
                if diff.abs() < 0.02 {
                    self.current_gains_db[i] = self.target_gains_db[i];
                } else {
                    self.current_gains_db[i] += diff * smooth;
                }
                self.coeffs[i] = Self::compute_peaking_coeffs(
                    self.sample_rate,
                    EQ_FREQUENCIES_HZ[i],
                    self.current_gains_db[i],
                    EQ_DEFAULT_Q,
                );
            }
        }

        for f in 0..frames {
            let mut l = pcm[f * 2] as f64;
            let mut r = pcm[f * 2 + 1] as f64;
            for b in 0..EQ_BAND_COUNT {
                if self.current_gains_db[b].abs() < 0.001 {
                    continue;
                }
                let c = &self.coeffs[b];
                l = self.state_l[b].process(l, c);
                r = self.state_r[b].process(r, c);
            }
            pcm[f * 2] = l.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16;
            pcm[f * 2 + 1] = r.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eq_disabled_is_bit_exact_passthrough() {
        let mut eq = GraphicEq10::new(44_100);
        eq.set_config(EqConfig {
            enabled: false,
            gains_db: [10.0, -8.0, 6.0, 0.0, 4.0, -4.0, 2.0, 5.0, -6.0, 9.0],
        });
        let mut buf: Vec<i16> = (0..256).map(|i| ((i as i32 - 128) * 120) as i16).collect();
        let expected = buf.clone();
        eq.process_in_place(&mut buf);
        assert_eq!(buf, expected);
    }

    #[test]
    fn eq_boost_and_cut_modulate_tone_amplitude() {
        let sr = 44_100u32;
        let freq = 1000.0_f64;
        let frames = 2048usize;
        let make_sine = || {
            let mut v = Vec::with_capacity(frames * 2);
            for n in 0..frames {
                let s = ((2.0 * PI * freq * (n as f64) / (sr as f64)).sin() * 6000.0) as i16;
                v.push(s);
                v.push(s);
            }
            v
        };

        let mut boost_eq = GraphicEq10::new(sr);
        boost_eq.set_config(EqConfig {
            enabled: true,
            gains_db: [0.0, 0.0, 0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 0.0],
        });
        let mut boosted = make_sine();
        for _ in 0..4 {
            let mut block = make_sine();
            boost_eq.process_in_place(&mut block);
            boosted = block;
        }
        let orig = make_sine();
        let orig_peak = orig.iter().map(|&x| x.abs() as i32).max().unwrap_or(0);
        let boost_peak = boosted[frames..].iter().map(|&x| x.abs() as i32).max().unwrap_or(0);
        assert!(
            boost_peak > orig_peak + 8000,
            "1kHz +10dB should strongly boost 1kHz sine: orig={orig_peak}, boosted={boost_peak}"
        );

        let mut cut_eq = GraphicEq10::new(sr);
        cut_eq.set_config(EqConfig {
            enabled: true,
            gains_db: [0.0, 0.0, 0.0, 0.0, 0.0, -10.0, 0.0, 0.0, 0.0, 0.0],
        });
        let mut cut = make_sine();
        for _ in 0..4 {
            let mut block = make_sine();
            cut_eq.process_in_place(&mut block);
            cut = block;
        }
        let cut_peak = cut[frames..].iter().map(|&x| x.abs() as i32).max().unwrap_or(0);
        assert!(
            cut_peak < orig_peak - 3000,
            "1kHz -10dB should attenuate 1kHz sine: orig={orig_peak}, cut={cut_peak}"
        );
    }
}