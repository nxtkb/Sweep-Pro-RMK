// The extended TPD1 view uses byte 47. Zero is reserved for the old protocol.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub enabled: bool,
    pub typing_exit: bool,
    pub protect_drag: bool,
    pub keep_modifiers: bool,
    pub timeout: u64,
    pub threshold: u16,
}
impl Settings {
    pub fn decode(byte: u8) -> Self {
        let n = byte.saturating_sub(1);
        Self {
            enabled: byte <= 240 && n & 1 == 0,
            typing_exit: n & 2 == 0,
            protect_drag: n & 4 == 0,
            keep_modifiers: n & 8 == 0,
            timeout: [600, 200, 400, 1000, 2000][(n as usize / 16) % 5],
            threshold: [2, 1, 4, 4][n as usize / 80],
        }
    }
}
#[derive(Default)]
pub struct Session {
    pub active: bool,
    pub held: u64,
    pub f_down: bool,
    last: u64,
}
impl Session {
    pub fn update(&mut self, s: Settings, now: u64, base: bool, motion: bool) {
        if !base || !s.enabled {
            self.active = false;
        } else if motion && !self.f_down {
            self.last = now;
            self.active = true;
        } else if now.saturating_sub(self.last) >= s.timeout && !(s.protect_drag && self.held != 0)
        {
            self.active = false;
        }
    }
    pub fn press(&mut self, s: Settings, now: u64, bit: u64, mouse: bool, modifier: bool) {
        if !self.active {
            return;
        }
        if self.f_down {
            self.active = false;
        } else if mouse {
            self.held |= bit;
            self.last = now;
        } else if s.typing_exit && !(modifier && s.keep_modifiers) {
            self.active = false;
        }
    }
    pub fn release(&mut self, now: u64, bit: u64) {
        if self.held & bit != 0 {
            self.held &= !bit;
            self.last = now;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mapping() {
        for i in 1..=240 {
            let s = Settings::decode(i);
            let n = i - 1;
            assert_eq!(s.enabled, n & 1 == 0);
            assert_eq!(s.threshold, [2, 1, 4][(n / 80) as usize]);
            assert_eq!(
                s.timeout,
                [600, 200, 400, 1000, 2000][(n / 16 % 5) as usize]
            );
        }
    }
    #[test]
    fn drag_and_release() {
        let mut a = Session::default();
        let s = Settings::decode(1);
        a.update(s, 10, true, true);
        a.press(s, 20, 4, true, false);
        a.update(s, 3000, true, false);
        assert!(a.active);
        a.release(3010, 4);
        a.update(s, 3609, true, false);
        assert!(a.active);
        a.update(s, 3610, true, false);
        assert!(!a.active);
    }
    #[test]
    fn base_and_typing() {
        let mut a = Session::default();
        let s = Settings::decode(1);
        a.update(s, 0, false, true);
        assert!(!a.active);
        a.update(s, 2, true, true);
        a.press(s, 3, 1, false, true);
        assert!(a.active);
        a.press(s, 4, 2, false, false);
        assert!(!a.active);
        a.update(s, 5, true, true);
        a.update(s, 6, false, false);
        assert!(!a.active);
        a.update(Settings::decode(2), 7, true, true);
        assert!(!a.active);
    }
    #[test]
    fn shortcut_has_priority() {
        let mut a = Session::default();
        let s = Settings::decode(3);
        a.update(s, 0, true, true);
        a.press(s, 1, 8, true, false);
        a.f_down = true;
        a.press(s, 2, 1, true, false);
        assert!(!a.active);
        a.update(s, 3, true, true);
        assert!(!a.active);
        a.release(4, 8);
        a.f_down = false;
        assert_eq!(a.held, 0);
        a.update(s, 5, true, true);
        assert!(a.active);
    }
}
