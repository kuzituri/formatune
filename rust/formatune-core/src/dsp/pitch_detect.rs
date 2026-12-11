/// Fast monophonic YIN pitch estimator for real-time per-channel piano roll visualization.
/// Returns `(midi_note, velocity)` where `midi_note` is in `12.0..=115.0` (or `-1.0` if
/// silent / unpitched noise) and `velocity` is normalized amplitude in `0.0..=1.0`.
pub fn detect_midi_note_and_amp(samples: &[f32], sample_rate: f32) -> (f32, f32) {
    let n = samples.len();
    if n < 32 || sample_rate < 4000.0 {
        return (-1.0, 0.0);
    }

    // Compute DC offset & RMS / peak amplitude
    let mut sum = 0.0f32;
    for &s in samples {
        sum += s;
    }
    let mean = sum / (n as f32);

    let mut energy = 0.0f32;
    let mut peak = 0.0f32;
    for &s in samples {
        let v = s - mean;
        energy += v * v;
        let a = v.abs();
        if a > peak {
            peak = a;
        }
    }
    let rms = (energy / (n as f32)).sqrt();
    if rms < 0.008 || peak < 0.015 {
        return (-1.0, 0.0);
    }
    let velocity = (rms * 3.2).clamp(0.0, 1.0);

    // YIN difference function over lags covering ~45 Hz .. 3600 Hz
    let min_lag = ((sample_rate / 3600.0).floor() as usize).max(2);
    let max_lag = ((sample_rate / 45.0).ceil() as usize).min(n / 2);
    if max_lag <= min_lag + 2 {
        return (-1.0, velocity);
    }

    let w = (n - max_lag).min(384);
    if w < 16 {
        return (-1.0, velocity);
    }
    // Use the newest window at the end of the ring buffer
    let start = n - w - max_lag;
    let step = if w > 192 { 2usize } else { 1usize };

    let mut running_sum = 0.0f32;
    let mut best_tau = 0usize;
    let mut best_cmndf = 1.0f32;
    let mut prev_cmndf = 1.0f32;
    let mut prev_prev_cmndf = 1.0f32;
    let mut found_below_thresh = false;

    // Threshold for harmonic periodicity (rejects white/percussion noise)
    const YIN_THRESHOLD: f32 = 0.24;

    let mut cmndf_at_best_minus1 = 1.0f32;
    let mut cmndf_at_best_plus1 = 1.0f32;
    let mut need_plus1 = false;

    for tau in 1..=max_lag {
        let mut diff = 0.0f32;
        let mut i = 0usize;
        while i < w {
            let d = (samples[start + i] - mean) - (samples[start + i + tau] - mean);
            diff += d * d;
            i += step;
        }
        running_sum += diff;
        let cmndf = if running_sum > 1e-12 {
            diff * (tau as f32) / running_sum
        } else {
            1.0
        };

        if need_plus1 {
            cmndf_at_best_plus1 = cmndf;
            break;
        }

        if tau >= min_lag {
            // Look for first local minimum below threshold
            if found_below_thresh {
                if cmndf >= prev_cmndf {
                    // prev_cmndf (at tau - 1) was the local minimum!
                    best_tau = tau - 1;
                    best_cmndf = prev_cmndf;
                    cmndf_at_best_minus1 = prev_prev_cmndf;
                    cmndf_at_best_plus1 = cmndf;
                    break;
                }
            } else if cmndf < YIN_THRESHOLD {
                found_below_thresh = true;
            }

            if cmndf < best_cmndf {
                best_cmndf = cmndf;
                best_tau = tau;
                cmndf_at_best_minus1 = prev_cmndf;
            }
        }

        prev_prev_cmndf = prev_cmndf;
        prev_cmndf = cmndf;

        if tau == max_lag && found_below_thresh && best_tau == 0 {
            best_tau = tau;
            best_cmndf = cmndf;
            cmndf_at_best_minus1 = prev_prev_cmndf;
            cmndf_at_best_plus1 = cmndf;
            need_plus1 = false;
        }
    }

    // Reject unpitched noise if no clear periodic dip was found
    if best_tau < min_lag || best_cmndf > 0.34 {
        return (-1.0, velocity);
    }

    // Parabolic interpolation around best_tau for sub-sample frequency precision
    let mut refined_tau = best_tau as f32;
    if best_tau > min_lag && best_tau < max_lag {
        let denom = cmndf_at_best_minus1 - 2.0 * best_cmndf + cmndf_at_best_plus1;
        if denom.abs() > 1e-6 {
            let delta = 0.5 * (cmndf_at_best_minus1 - cmndf_at_best_plus1) / denom;
            if delta.is_finite() && delta.abs() < 1.0 {
                refined_tau += delta;
            }
        }
    }

    if refined_tau <= 1.0 {
        return (-1.0, velocity);
    }
    let freq_hz = sample_rate / refined_tau;
    if !(27.5..=4200.0).contains(&freq_hz) {
        return (-1.0, velocity);
    }

    let midi = 69.0 + 12.0 * (freq_hz / 440.0).log2();
    if !midi.is_finite() || !(12.0..=115.0).contains(&midi) {
        return (-1.0, velocity);
    }
    (midi, velocity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn yin_detects_a4_and_c3_accurately() {
        let sr = 44_100.0f32;
        let a4: Vec<f32> = (0..1024)
            .map(|i| (2.0 * PI * 440.0 * (i as f32) / sr).sin() * 0.5)
            .collect();
        let (midi_a4, vel_a4) = detect_midi_note_and_amp(&a4, sr);
        assert!((midi_a4 - 69.0).abs() < 0.25, "Expected A4 (69), got {midi_a4}");
        assert!(vel_a4 > 0.3);

        let c3: Vec<f32> = (0..1024)
            .map(|i| (2.0 * PI * 130.8128 * (i as f32) / sr).sin() * 0.4)
            .collect();
        let (midi_c3, _) = detect_midi_note_and_amp(&c3, sr);
        assert!((midi_c3 - 48.0).abs() < 0.3, "Expected C3 (48), got {midi_c3}");
    }

    #[test]
    fn yin_returns_unpitched_for_silence() {
        let silent = vec![0.0f32; 1024];
        let (midi, vel) = detect_midi_note_and_amp(&silent, 44_100.0);
        assert!(midi < 0.0);
        assert_eq!(vel, 0.0);
    }
}