// Health and configuration acknowledgments are independent. An older right half
// can acknowledge settings without ever sending a health message.
pub const EXPIRE_MS: u64 = 40_000;
const STARTUP_MS: u64 = 5_000;
#[derive(Default)]
pub struct Remote {
    pub linked: bool,
    pub report: Option<(u8, u64)>,
}
impl Remote {
    pub fn status(&self, enabled: bool, synced: bool, now: u64) -> (u8, Option<u64>) {
        if !enabled {
            return (2, None);
        } // OFF
        if !self.linked {
            // Allow the initial BLE discovery to finish before announcing a loss.
            return if now < STARTUP_MS {
                (0, Some(STARTUP_MS))
            } else {
                (4, None)
            };
        } // LOST
        let Some((code, at)) = self.report else {
            return (0, None);
        };
        let deadline = at + EXPIRE_MS;
        if now >= deadline {
            return (0, None);
        }
        // Only display OK after the current settings have also been acknowledged.
        (if code == 1 && !synced { 0 } else { code }, Some(deadline))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connection_config_and_sensor_are_distinct() {
        let mut remote = Remote::default();
        assert_eq!(remote.status(true, true, 0), (0, Some(STARTUP_MS)));
        assert_eq!(remote.status(true, true, STARTUP_MS).0, 4);
        remote.linked = true;
        assert_eq!(remote.status(true, true, 0).0, 0);
        remote.report = Some((1, 5));
        assert_eq!(remote.status(true, false, 6).0, 0);
        assert_eq!(remote.status(true, true, 6), (1, Some(40005)));
        assert_eq!(remote.status(true, true, 40005).0, 0);
        remote.report = Some((3, 41000));
        assert_eq!(remote.status(true, true, 41000).0, 3);
        assert_eq!(remote.status(false, true, 41000).0, 2);
        remote.linked = false;
        assert_eq!(remote.status(true, true, 41000).0, 4);
    }
}
