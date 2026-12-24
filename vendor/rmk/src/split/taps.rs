#[derive(Default)]
pub(crate) struct Taps {
    owner: u32,
    deadline: u64,
    last_poll: u64,
    first: Option<u64>,
    count: u8,
    swallowed: bool,
    down: bool,
}

impl Taps {
    pub const fn new() -> Self {
        Self {
            owner: 0,
            deadline: 0,
            last_poll: 0,
            first: None,
            count: 0,
            swallowed: false,
            down: false,
        }
    }

    fn active(&self, now: u64) -> bool {
        now < self.deadline && now.saturating_sub(self.last_poll) < 1500
    }

    pub fn start(&mut self, now: u64) -> Option<u32> {
        if self.active(now) {
            return None;
        }
        self.owner = self.owner.wrapping_add(1).max(1);
        self.deadline = now + 10_000;
        self.last_poll = now;
        self.reset();
        Some(self.owner)
    }

    pub fn cancel(&mut self, owner: u32) {
        if owner == self.owner {
            self.deadline = 0;
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.count = 0;
        self.first = None;
    }

    fn expire(&mut self, now: u64) {
        if self.count < 5
            && self
                .first
                .is_some_and(|first| now.saturating_sub(first) > 2000)
        {
            self.reset();
        }
    }

    pub fn poll(&mut self, owner: u32, now: u64) -> Option<u8> {
        if self.owner != owner || !self.active(now) {
            return None;
        }
        self.last_poll = now;
        self.expire(now);
        Some(self.count)
    }

    pub fn edge(&mut self, q: bool, pressed: bool, now: u64) -> bool {
        if !q {
            if pressed && self.count < 5 {
                self.reset();
            }
            return false;
        }
        if pressed == self.down {
            return self.swallowed;
        }
        self.down = pressed;
        self.expire(now);
        if pressed {
            self.swallowed = self.active(now);
            if self.swallowed && self.count < 5 {
                self.first.get_or_insert(now);
            }
            return self.swallowed;
        }
        let captured = core::mem::take(&mut self.swallowed);
        if captured && self.active(now) && self.first.is_some() && self.count < 5 {
            self.count += 1;
        }
        captured
    }
}

#[cfg(test)]
mod tests {
    use super::Taps;

    #[test]
    fn physical_cycles_only() {
        let mut taps = Taps::new();
        assert!(!taps.edge(true, true, 0));
        let owner = taps.start(1).unwrap();
        assert!(!taps.edge(true, false, 2));
        for index in 1..=5 {
            let time = index * 180;
            assert!(taps.edge(true, true, time));
            assert!(taps.edge(true, true, time + 1));
            assert_eq!(taps.poll(owner, time + 2), Some(index as u8 - 1));
            assert!(taps.edge(true, false, time + 50));
        }
        assert_eq!(taps.poll(owner, 980), Some(5));
        taps.cancel(owner);
        assert!(!taps.edge(true, true, 990));
    }

    #[test]
    fn slow_taps_restart_and_missing_polls_release_capture() {
        let mut taps = Taps::new();
        let owner = taps.start(0).unwrap();
        for time in [10, 510, 1010, 1510, 2110] {
            taps.edge(true, true, time);
            taps.edge(true, false, time + 30);
            taps.poll(owner, time + 40);
        }
        assert_eq!(taps.poll(owner, 2170), Some(1));
        assert!(!taps.edge(true, true, 4000));
        assert!(!taps.edge(true, false, 4010));
        assert!(taps.poll(owner, 4020).is_none());
    }

    #[test]
    fn interruption_expiry_and_ownership() {
        let mut taps = Taps::new();
        let owner = taps.start(0).unwrap();
        assert!(taps.start(1).is_none());
        taps.edge(true, true, 100);
        taps.edge(true, false, 200);
        taps.edge(false, true, 300);
        assert_eq!(taps.poll(owner, 400), Some(0));
        taps.edge(true, true, 500);
        taps.edge(true, false, 600);
        for time in [1000, 2000, 3000] {
            taps.poll(owner, time);
        }
        assert_eq!(taps.poll(owner, 3100), Some(0));
        for time in 4..10 {
            taps.poll(owner, time * 1000);
        }
        assert!(taps.edge(true, true, 9999));
        assert_eq!(taps.poll(owner, 10000), None);
        let next = taps.start(10001).unwrap();
        assert!(taps.edge(true, false, 10002));
        assert_eq!(taps.poll(next, 10003), Some(0));
        assert_eq!(taps.poll(owner, 10004), None);
        assert!(!taps.edge(true, true, 12000));
    }
}
