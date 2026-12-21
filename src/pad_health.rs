// Sensor-side health. RDY is event driven, so silence alone is not an error.
pub const CHECKING: u8 = 0;
pub const OK: u8 = 1;
pub const ERR: u8 = 3;
pub const PROBE_MS: u64 = 15_000;
pub const STALE_MS: u64 = 22_000;

#[derive(Default)]
pub struct Health {
    pub failures: u8,
    pub state: u8,
    pub last_good: u64,
}

impl Health {
    pub fn fail(&mut self) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= 3 {
            self.state = ERR;
        }
    }
    pub fn good(&mut self, now: u64) {
        self.state = OK;
        self.last_good = now;
        self.failures = 0;
    }
    pub fn needs_probe(&self, now: u64) -> bool {
        self.failures != 0 || now.saturating_sub(self.last_good) >= PROBE_MS
    }
    pub fn report(&self, now: u64) -> u8 {
        if now.saturating_sub(self.last_good) >= STALE_MS {
            ERR
        } else {
            self.state
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_retry_stall_recovery() {
        let mut h = Health::default();
        assert_eq!(h.report(0), CHECKING);
        h.good(100);
        assert!(!h.needs_probe(15000));
        assert!(h.needs_probe(15100));
        assert_eq!(h.report(15100), OK);
        for _ in 0..2 {
            h.fail();
            assert_eq!(h.report(15100), OK);
        }
        h.fail();
        assert_eq!(h.report(15100), ERR);
        h.good(16000);
        assert_eq!(h.report(16000), OK);
        assert_eq!(h.report(39000), ERR);
        h.good(40000);
        assert_eq!(h.report(40000), OK);
    }
}
