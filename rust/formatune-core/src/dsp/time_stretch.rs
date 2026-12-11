use std::f32::consts::PI;

/// Real-time stereo WSOLA (Waveform Similarity Overlap-Add) time-stretcher.
/// Changes playback speed (0.25x ..= 4.0x) without altering pitch.
pub struct WsolaStretcher {
    /// Analysis/synthesis window size in stereo frames (~28 ms at 44.1 kHz).
    win_frames: usize,
    /// Synthesis hop size in stereo frames (50% overlap).
    syn_hop: usize,
    /// Search tolerance radius in stereo frames (+/- ~7 ms).
    search_radius: usize,
    /// Hann window weights for overlap-add (length = win_frames).
    hann: Vec<f32>,
    /// Input buffer of stereo frames [L, R].
    in_buf: Vec<[f32; 2]>,
    /// Fractional analysis read cursor into `in_buf`.
    in_cursor: f64,
    /// Overlap-add tail from the second half of the previous frame (length = syn_hop).
    ola_tail: Vec<[f32; 2]>,
    /// Ready output stereo frames waiting to be drained.
    out_buf: Vec<[f32; 2]>,
    /// Read index into `out_buf`.
    out_read: usize,
    /// Previous chosen window's natural continuation reference (length = syn_hop).
    prev_natural: Vec<[f32; 2]>,
    /// Whether `prev_natural` has been seeded yet.
    has_prev: bool,
    /// Scratch buffer for pulling i16 stereo samples from the upstream decoder.
    scratch_i16: Vec<i16>,
}

impl WsolaStretcher {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as usize;
        // ~28ms window, forced even so syn_hop = win_frames / 2 gives exact 50% Hann COLA
        let mut win_frames = ((sr * 28) / 1000).clamp(256, 4096);
        if win_frames % 2 != 0 {
            win_frames += 1;
        }
        let syn_hop = win_frames / 2;
        let search_radius = ((sr * 7) / 1000).clamp(32, syn_hop / 2);

        let mut hann = Vec::with_capacity(win_frames);
        for i in 0..win_frames {
            // Periodic Hann window: w[i] + w[i + N/2] == 1.0 exactly
            let w = 0.5 * (1.0 - (2.0 * PI * (i as f32) / (win_frames as f32)).cos());
            hann.push(w);
        }

        Self {
            win_frames,
            syn_hop,
            search_radius,
            hann,
            in_buf: Vec::with_capacity(win_frames * 4),
            in_cursor: 0.0,
            ola_tail: vec![[0.0, 0.0]; syn_hop],
            out_buf: Vec::with_capacity(win_frames * 2),
            out_read: 0,
            prev_natural: vec![[0.0, 0.0]; syn_hop],
            has_prev: false,
            scratch_i16: vec![0; 2048],
        }
    }

    pub fn reset(&mut self) {
        self.in_buf.clear();
        self.in_cursor = 0.0;
        self.ola_tail.fill([0.0, 0.0]);
        self.out_buf.clear();
        self.out_read = 0;
        self.prev_natural.fill([0.0, 0.0]);
        self.has_prev = false;
    }

    /// Renders `out.len() / 2` stereo frames into `out` at the given `speed` (0.25 ..= 4.0)
    /// without altering pitch, pulling source frames from `pull_source` as needed.
    pub fn render<F>(
        &mut self,
        out: &mut [i16],
        speed: f64,
        mut pull_source: F,
    ) -> Result<(), String>
    where
        F: FnMut(&mut [i16]) -> Result<(), String>,
    {
        let out_frames = out.len() / 2;
        if out_frames == 0 {
            return Ok(());
        }

        let speed = if speed.is_finite() { speed.clamp(0.25, 4.0) } else { 1.0 };
        if (speed - 1.0).abs() < 1e-3 {
            if !self.in_buf.is_empty() || self.has_prev {
                self.reset();
            }
            return pull_source(out);
        }

        let mut written = 0usize;
        while written < out_frames {
            let avail = self.out_buf.len().saturating_sub(self.out_read);
            if avail > 0 {
                let take = avail.min(out_frames - written);
                for i in 0..take {
                    let frame = self.out_buf[self.out_read + i];
                    let dst = (written + i) * 2;
                    out[dst] = frame[0].round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
                    out[dst + 1] = frame[1].round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
                }
                self.out_read += take;
                written += take;
                if self.out_read >= self.out_buf.len() {
                    self.out_buf.clear();
                    self.out_read = 0;
                }
                continue;
            }

            // Produce one synthesis hop (syn_hop frames)
            self.produce_hop(speed, &mut pull_source)?;
        }

        Ok(())
    }

    fn produce_hop<F>(&mut self, speed: f64, pull_source: &mut F) -> Result<(), String>
    where
        F: FnMut(&mut [i16]) -> Result<(), String>,
    {
        let nominal = self.in_cursor.round().max(0.0) as usize;
        let search_lo = nominal.saturating_sub(self.search_radius);
        let search_hi = nominal + self.search_radius;
        // Need enough frames to cover search_hi + win_frames + syn_hop (for natural continuation)
        let needed_total = search_hi + self.win_frames + self.syn_hop;

        while self.in_buf.len() < needed_total {
            let pull_frames = (needed_total - self.in_buf.len()).max(512);
            let pull_samples = pull_frames * 2;
            if self.scratch_i16.len() < pull_samples {
                self.scratch_i16.resize(pull_samples, 0);
            }
            pull_source(&mut self.scratch_i16[..pull_samples])?;
            for pair in self.scratch_i16[..pull_samples].chunks_exact(2) {
                self.in_buf.push([pair[0] as f32, pair[1] as f32]);
            }
        }

        // Find the offset within [search_lo ..= search_hi] whose first half best matches prev_natural
        let best_pos = if !self.has_prev {
            nominal
        } else {
            let mut best = nominal;
            let mut best_score = f32::NEG_INFINITY;
            // Subsample correlation by 4 for low CPU usage on mobile
            let step = 4usize;
            for cand in search_lo..=search_hi {
                let mut dot = 0.0f32;
                let mut energy = 1e-6f32;
                let mut i = 0usize;
                while i < self.syn_hop {
                    let a = self.in_buf[cand + i];
                    let b = self.prev_natural[i];
                    let am = a[0] + a[1];
                    let bm = b[0] + b[1];
                    dot += am * bm;
                    energy += am * am;
                    i += step;
                }
                let score = dot / energy.sqrt();
                if score > best_score {
                    best_score = score;
                    best = cand;
                }
            }
            best
        };

        // Overlap-add first half of chosen window with previous tail -> emit syn_hop frames
        self.out_buf.clear();
        self.out_read = 0;
        if !self.has_prev {
            for i in 0..self.syn_hop {
                self.out_buf.push(self.in_buf[best_pos + i]);
            }
        } else {
            for i in 0..self.syn_hop {
                let w = self.hann[i];
                let s = self.in_buf[best_pos + i];
                let prev = self.ola_tail[i];
                self.out_buf.push([prev[0] + s[0] * w, prev[1] + s[1] * w]);
            }
        }

        // Store weighted second half as next overlap-add tail
        for i in 0..self.syn_hop {
            let w = self.hann[self.syn_hop + i];
            let s = self.in_buf[best_pos + self.syn_hop + i];
            self.ola_tail[i] = [s[0] * w, s[1] * w];
        }

        // Store natural continuation starting at best_pos + syn_hop for next hop correlation
        for i in 0..self.syn_hop {
            self.prev_natural[i] = self.in_buf[best_pos + self.syn_hop + i];
        }
        self.has_prev = true;

        // Advance analysis cursor by syn_hop * speed
        self.in_cursor += (self.syn_hop as f64) * speed;

        // Compact consumed prefix while preserving search_radius lookback
        let min_keep = (self.in_cursor.floor() as usize)
            .saturating_sub(self.search_radius)
            .min(self.in_buf.len());
        if min_keep > self.win_frames {
            self.in_buf.drain(0..min_keep);
            self.in_cursor = (self.in_cursor - min_keep as f64).max(0.0);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wsola_unit_speed_is_exact_passthrough() {
        let mut ts = WsolaStretcher::new(44_100);
        let mut out = vec![0i16; 512];
        ts.render(&mut out, 1.0, |buf| {
            for (i, s) in buf.iter_mut().enumerate() {
                *s = ((i as i32 * 37) % 10_000) as i16;
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(out[0], 0);
        assert_eq!(out[1], 37);
        assert_eq!(out[10], 370);
    }

    #[test]
    fn wsola_faster_speed_consumes_more_input_and_preserves_pitch() {
        let sr = 44_100u32;
        let mut ts = WsolaStretcher::new(sr);
        let mut src_idx = 0usize;
        let freq = 440.0f64;
        let mut out = vec![0i16; 8192 * 2]; // 8192 stereo frames

        ts.render(&mut out, 1.5, |buf| {
            for pair in buf.chunks_exact_mut(2) {
                let s = ((2.0 * std::f64::consts::PI * freq * (src_idx as f64) / (sr as f64)).sin()
                    * 12_000.0) as i16;
                pair[0] = s;
                pair[1] = s;
                src_idx += 1;
            }
            Ok(())
        })
        .unwrap();

        // At 1.5x speed, 8192 output frames should consume roughly ~12288+ input frames
        assert!(
            src_idx >= 11_000,
            "Expected >=11000 input frames at 1.5x speed, got {src_idx}"
        );

        // Estimate dominant frequency from zero-crossings in the steady second half
        let start = 4096;
        let mut crossings = 0usize;
        for f in (start + 1)..8192 {
            if out[(f - 1) * 2] <= 0 && out[f * 2] > 0 {
                crossings += 1;
            }
        }
        let est_hz = (crossings as f64) * (sr as f64) / ((8192 - start) as f64);
        assert!(
            (est_hz - freq).abs() < 35.0,
            "Pitch should remain near {freq} Hz at 1.5x tempo, got {est_hz:.1} Hz"
        );
    }

    #[test]
    fn wsola_extreme_speed_4x_and_dynamic_sweep_never_panics() {
        let mut ts = WsolaStretcher::new(44_100);
        let mut out = vec![0i16; 1024];
        for &speed in &[4.0, 3.5, 2.0, 0.25, 0.5, 4.0, 1.0, 4.0] {
            for _ in 0..8 {
                ts.render(&mut out, speed, |buf| {
                    buf.fill(1000);
                    Ok(())
                })
                .unwrap();
            }
        }
    }
}