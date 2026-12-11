use crate::metadata::{LoopMode, PlaybackConfig, TrackMetadata};

/// Controls finite loop counts, default track lengths, infinite looping,
/// and sample-accurate smooth fade-out envelopes.
#[derive(Debug, Clone)]
pub struct LoopFadeController {
    sample_rate: u32,
    /// Elapsed musical timeline in fractional frames at current sample rate.
    position_frames: f64,
    fade_start_ms: Option<u64>,
    fade_duration_ms: u64,
    finished: bool,
}

impl LoopFadeController {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            position_frames: 0.0,
            fade_start_ms: Some(150_000),
            fade_duration_ms: 8_000,
            finished: false,
        }
    }

    pub fn reconfigure(&mut self, metadata: &TrackMetadata, config: &PlaybackConfig) {
        let one_shot_no_fade = metadata.length_ms.is_some()
            && metadata.loop_length_ms.is_none()
            && metadata.fade_length_ms == Some(0);
        self.fade_duration_ms = if one_shot_no_fade {
            0
        } else {
            (config.fade_secs as u64) * 1000
        };

        match config.loop_mode {
            LoopMode::Infinite => {
                self.fade_start_ms = None;
                self.finished = false;
            }
            LoopMode::Finite => {
                let start_ms = Self::compute_fade_start_ms(metadata, config);
                self.fade_start_ms = Some(start_ms);
                // Re-evaluate finished status if user lengthened track/loops mid-play
                let pos_ms = self.position_ms();
                if pos_ms < start_ms + self.fade_duration_ms {
                    self.finished = false;
                }
            }
        }
    }

    pub fn compute_fade_start_ms(metadata: &TrackMetadata, config: &PlaybackConfig) -> u64 {
        let loops = config.loop_count.clamp(1, 10) as u64;
        if let (Some(intro), Some(loop_len)) = (metadata.intro_length_ms, metadata.loop_length_ms) {
            if loop_len > 0 {
                return intro.saturating_add(loop_len.saturating_mul(loops));
            }
        }
        if let Some(len) = metadata.length_ms {
            if len > 0 {
                return len;
            }
        }
        (config.default_length_secs.clamp(10, 600) as u64) * 1000
    }

    pub fn reset(&mut self) {
        self.position_frames = 0.0;
        self.finished = false;
    }

    pub fn seek_ms(&mut self, ms: u64) {
        self.position_frames = (ms as f64) * (self.sample_rate as f64) / 1000.0;
        self.finished = false;
    }

    pub fn position_ms(&self) -> u64 {
        ((self.position_frames * 1000.0) / (self.sample_rate as f64)).max(0.0) as u64
    }

    pub fn position_ms_f64(&self) -> f64 {
        ((self.position_frames * 1000.0) / (self.sample_rate as f64)).max(0.0)
    }

    pub fn fade_start_ms(&self) -> Option<u64> {
        self.fade_start_ms
    }

    pub fn effective_duration_ms(&self, metadata: &TrackMetadata, config: &PlaybackConfig) -> u64 {
        let base = Self::compute_fade_start_ms(metadata, config);
        let one_shot_no_fade = metadata.length_ms.is_some()
            && metadata.loop_length_ms.is_none()
            && metadata.fade_length_ms == Some(0);
        match config.loop_mode {
            LoopMode::Infinite => base,
            LoopMode::Finite => {
                let fade = if one_shot_no_fade {
                    0
                } else {
                    (config.fade_secs as u64) * 1000
                };
                base.saturating_add(fade)
            }
        }
    }

    pub fn is_fading(&self) -> bool {
        if let Some(start) = self.fade_start_ms {
            let pos = self.position_ms();
            pos >= start && !self.finished
        } else {
            false
        }
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Applies fade envelope in-place on interleaved stereo `pcm` and advances position.
    /// `tempo_scale` scales how fast musical timeline advances per output frame.
    /// Returns `true` if the track has completed fading out.
    pub fn process_in_place(&mut self, pcm: &mut [i16], tempo_scale: f64) -> bool {
        let frames = pcm.len() / 2;
        if frames == 0 {
            return self.finished;
        }

        let sr = self.sample_rate as f64;
        let step = tempo_scale.clamp(0.1, 4.0);

        let Some(fade_start_ms) = self.fade_start_ms else {
            // Infinite loop mode: just track position without fading
            self.position_frames += (frames as f64) * step;
            return false;
        };

        let fade_start_frames = (fade_start_ms as f64) * sr / 1000.0;
        let fade_dur_frames = (self.fade_duration_ms as f64) * sr / 1000.0;

        for i in 0..frames {
            let cur = self.position_frames;
            if cur >= fade_start_frames {
                if fade_dur_frames <= 1.0 {
                    pcm[i * 2] = 0;
                    pcm[i * 2 + 1] = 0;
                    self.finished = true;
                } else {
                    let progress = ((cur - fade_start_frames) / fade_dur_frames).clamp(0.0, 1.0);
                    // Smooth quadratic fade-out curve (sounds linear in perceived loudness)
                    let gain = (1.0 - progress) * (1.0 - progress);
                    pcm[i * 2] = ((pcm[i * 2] as f64) * gain).round() as i16;
                    pcm[i * 2 + 1] = ((pcm[i * 2 + 1] as f64) * gain).round() as i16;
                    if progress >= 1.0 {
                        self.finished = true;
                    }
                }
            }
            self.position_frames += step;
        }

        self.finished
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finite_fade_reaches_zero_and_finishes() {
        let mut ctrl = LoopFadeController::new(1000); // 1kHz for simple math
        let meta = TrackMetadata {
            intro_length_ms: Some(1000),
            loop_length_ms: Some(1000),
            ..Default::default()
        };
        let cfg = PlaybackConfig {
            loop_mode: LoopMode::Finite,
            loop_count: 2,
            fade_secs: 1,
            ..Default::default()
        };
        ctrl.reconfigure(&meta, &cfg);
        assert_eq!(ctrl.fade_start_ms(), Some(3000)); // 1000 + 1000*2

        // Jump near fade start
        ctrl.seek_ms(2990);
        let mut buf = vec![10_000i16; 2040]; // 1020 frames = 1020ms
        let ended = ctrl.process_in_place(&mut buf, 1.0);
        assert!(ended);
        assert_eq!(buf[0], 10_000); // Before fade
        assert_eq!(buf[buf.len() - 1], 0); // After fade complete
    }

    #[test]
    fn infinite_loop_never_fades() {
        let mut ctrl = LoopFadeController::new(1000);
        let meta = TrackMetadata::default();
        let cfg = PlaybackConfig {
            loop_mode: LoopMode::Infinite,
            ..Default::default()
        };
        ctrl.reconfigure(&meta, &cfg);
        assert_eq!(ctrl.fade_start_ms(), None);

        ctrl.seek_ms(999_000);
        let mut buf = vec![10_000i16; 200];
        assert!(!ctrl.process_in_place(&mut buf, 1.0));
        assert_eq!(buf[199], 10_000);
    }
}
