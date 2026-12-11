/// High-quality real-time stereo resampler (Catmull-Rom 4-point cubic interpolation)
/// used for pitch shifting (-12 ..= +12 semitones).
pub struct PitchResampler {
    /// Interleaved stereo ring/deque buffer of source samples (L, R, L, R, ...).
    /// Always keeps at least 1 previous history frame when active so cubic interpolation
    /// has smooth boundary continuity across render calls.
    src_frames: Vec<[f32; 2]>,
    /// Fractional frame index into `src_frames`.
    phase: f64,
    /// Temporary scratch buffer for pulling i16 stereo samples from the decoder.
    scratch_i16: Vec<i16>,
}

impl Default for PitchResampler {
    fn default() -> Self {
        Self::new()
    }
}

impl PitchResampler {
    pub fn new() -> Self {
        Self {
            src_frames: Vec::with_capacity(2048),
            phase: 1.0,
            scratch_i16: vec![0; 1024],
        }
    }

    pub fn reset(&mut self) {
        self.src_frames.clear();
        // Seed one silent lead-in frame for 4-point interpolation (idx - 1)
        self.src_frames.push([0.0, 0.0]);
        self.phase = 1.0;
    }

    /// Converts semitones (-12..+12) to playback frequency ratio (0.5..2.0).
    pub fn ratio_from_semitones(semitones: f64) -> f64 {
        let s = if semitones.is_finite() { semitones.clamp(-12.0, 12.0) } else { 0.0 };
        2.0_f64.powf(s / 12.0)
    }

    /// Renders `out.len() / 2` stereo frames into `out`, pulling from `pull_source` as needed.
    /// Returns the number of source frames consumed from the decoder.
    pub fn render<F>(
        &mut self,
        out: &mut [i16],
        semitones: f64,
        mut pull_source: F,
    ) -> Result<usize, String>
    where
        F: FnMut(&mut [i16]) -> Result<(), String>,
    {
        let out_frames = out.len() / 2;
        if out_frames == 0 {
            return Ok(0);
        }

        // Exact zero-overhead passthrough when pitch is neutral
        if semitones.abs() < 1e-4 {
            if self.src_frames.len() > 1 {
                self.reset();
            }
            pull_source(out)?;
            return Ok(out_frames);
        }

        if self.src_frames.is_empty() {
            self.src_frames.push([0.0, 0.0]);
            self.phase = 1.0;
        }

        let ratio = Self::ratio_from_semitones(semitones);
        let mut total_pulled_frames = 0usize;

        for frame_idx in 0..out_frames {
            let base = self.phase.floor() as usize;
            // Need base - 1, base, base + 1, base + 2 => at least base + 3 frames in buffer
            let required = base + 3;
            while self.src_frames.len() < required {
                let needed_frames = (required - self.src_frames.len()).max(256);
                let needed_samples = needed_frames * 2;
                if self.scratch_i16.len() < needed_samples {
                    self.scratch_i16.resize(needed_samples, 0);
                }
                pull_source(&mut self.scratch_i16[..needed_samples])?;
                for chunk in self.scratch_i16[..needed_samples].chunks_exact(2) {
                    self.src_frames.push([chunk[0] as f32, chunk[1] as f32]);
                }
                total_pulled_frames += needed_frames;
            }

            let frac = (self.phase - base as f64) as f32;
            let p0 = self.src_frames[base.saturating_sub(1)];
            let p1 = self.src_frames[base];
            let p2 = self.src_frames[base + 1];
            let p3 = self.src_frames[base + 2];

            let l = catmull_rom(p0[0], p1[0], p2[0], p3[0], frac);
            let r = catmull_rom(p0[1], p1[1], p2[1], p3[1], frac);

            out[frame_idx * 2] = l.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            out[frame_idx * 2 + 1] = r.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;

            self.phase += ratio;
        }

        // Compact consumed frames while preserving 1 lookback frame
        let base_after = self.phase.floor() as usize;
        if base_after > 1 {
            let drop_count = (base_after - 1).min(self.src_frames.len());
            self.src_frames.drain(0..drop_count);
            self.phase = (self.phase - drop_count as f64).max(0.0);
        }

        Ok(total_pulled_frames)
    }
}

#[inline]
fn catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * y1)
        + (-y0 + y2) * t
        + (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t2
        + (-y0 + 3.0 * y1 - 3.0 * y2 + y3) * t3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_octave_up_doubles_consumption() {
        let mut rs = PitchResampler::new();
        let mut out = vec![0i16; 512]; // 256 stereo frames
        let pulled = rs
            .render(&mut out, 12.0, |buf| {
                for s in buf.iter_mut() {
                    *s = 1000;
                }
                Ok(())
            })
            .unwrap();
        assert!(pulled >= 512);
        // DC signal should remain ~1000 after interpolation
        assert!((out[100] - 1000).abs() <= 2);
    }
}
