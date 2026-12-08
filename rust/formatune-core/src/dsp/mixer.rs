use crate::metadata::VoiceInfo;

/// Manages per-channel Mute and Solo states and computes the effective hardware mute bitmask.
#[derive(Debug, Clone, Default)]
pub struct ChannelMixer {
    names: Vec<String>,
    muted: Vec<bool>,
    solo: Vec<bool>,
}

impl ChannelMixer {
    pub fn new(voice_names: Vec<String>) -> Self {
        let count = voice_names.len();
        Self {
            names: voice_names,
            muted: vec![false; count],
            solo: vec![false; count],
        }
    }

    pub fn set_voices(&mut self, voice_names: Vec<String>) {
        let count = voice_names.len();
        self.names = voice_names;
        self.muted = vec![false; count];
        self.solo = vec![false; count];
    }

    pub fn count(&self) -> usize {
        self.names.len()
    }

    pub fn toggle_mute(&mut self, index: usize) -> bool {
        if index >= self.muted.len() {
            return false;
        }
        self.muted[index] = !self.muted[index];
        // If user explicitly mutes a soloed channel, unsolo it so intent is unambiguous.
        if self.muted[index] && self.solo[index] {
            self.solo[index] = false;
        }
        true
    }

    pub fn set_mute(&mut self, index: usize, muted: bool) -> bool {
        if index >= self.muted.len() {
            return false;
        }
        self.muted[index] = muted;
        if muted && self.solo[index] {
            self.solo[index] = false;
        }
        true
    }

    pub fn toggle_solo(&mut self, index: usize) -> bool {
        if index >= self.solo.len() {
            return false;
        }
        self.solo[index] = !self.solo[index];
        if self.solo[index] {
            self.muted[index] = false;
        }
        true
    }

    pub fn set_solo(&mut self, index: usize, solo: bool) -> bool {
        if index >= self.solo.len() {
            return false;
        }
        self.solo[index] = solo;
        if solo {
            self.muted[index] = false;
        }
        true
    }

    pub fn reset(&mut self) {
        self.muted.fill(false);
        self.solo.fill(false);
    }

    pub fn any_solo(&self) -> bool {
        self.solo.iter().any(|&s| s)
    }

    /// Returns a bitmask where bit `i` = 1 means voice `i` is muted.
    pub fn effective_mute_mask(&self) -> u32 {
        let has_solo = self.any_solo();
        let mut mask = 0u32;
        for i in 0..self.names.len().min(32) {
            let is_muted = if has_solo {
                !self.solo[i]
            } else {
                self.muted[i]
            };
            if is_muted {
                mask |= 1u32 << i;
            }
        }
        mask
    }

    pub fn voices(&self) -> Vec<VoiceInfo> {
        let has_solo = self.any_solo();
        (0..self.names.len())
            .map(|i| {
                let active = if has_solo {
                    self.solo[i]
                } else {
                    !self.muted[i]
                };
                VoiceInfo {
                    index: i,
                    name: self.names[i].clone(),
                    muted: self.muted[i],
                    solo: self.solo[i],
                    active,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mute_and_solo_mask_semantics() {
        let mut mixer = ChannelMixer::new(vec![
            "Pulse 1".into(),
            "Pulse 2".into(),
            "Triangle".into(),
            "Noise".into(),
        ]);
        assert_eq!(mixer.effective_mute_mask(), 0);

        mixer.toggle_mute(1);
        assert_eq!(mixer.effective_mute_mask(), 0b0010);

        // Soloing ch2 mutes everything except ch2
        mixer.toggle_solo(2);
        assert_eq!(mixer.effective_mute_mask(), 0b1011);

        // Soloing ch0 as well keeps ch0 and ch2 audible
        mixer.toggle_solo(0);
        assert_eq!(mixer.effective_mute_mask(), 0b1010);

        // Reset unmutes all
        mixer.reset();
        assert_eq!(mixer.effective_mute_mask(), 0);
    }
}
