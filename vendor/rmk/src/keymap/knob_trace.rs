// Sweep Pro only. The gated Rynk matrix response is 32 bytes; the first 8
// are the usual four 10-column rows. The extension is never sent on VIA.
// A short rolling window (not a destructive dequeue) tolerates retries.
#[derive(Default)]
pub(crate) struct KnobTrace {
    last_read: Option<u64>,
    sequence: u16,
    len: u8,
    events: [[u8; 3]; 6],
}

impl KnobTrace {
    fn active(&self, now: u64) -> bool {
        self.last_read.is_some_and(|t| now.saturating_sub(t) < 800)
    }

    pub(crate) fn push(&mut self, now: u64, layer: u8, id: u8, action: u8) {
        if !self.active(now) || layer > 31 || id > 1 || action > 2 {
            return;
        }
        self.sequence = self.sequence.wrapping_add(1);
        let [lo, hi] = (now as u16).to_le_bytes();
        self.events.rotate_left(1);
        self.events[5] = [lo, hi, (layer << 3) | (action << 1) | id];
        self.len = (self.len + 1).min(6);
    }

    pub(crate) fn write(&mut self, now: u64, dest: &mut [u8]) {
        if dest.len() != 24 {
            return;
        }
        if !self.active(now) {
            self.events.fill([0; 3]);
            self.len = 0;
        }
        self.last_read = Some(now);
        dest[..3].copy_from_slice(b"NK1");
        dest[3..5].copy_from_slice(&self.sequence.to_le_bytes());
        dest[5] = self.len;
        for (chunk, event) in dest[6..].chunks_exact_mut(3).zip(self.events) {
            chunk.copy_from_slice(&event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lease_and_ring() {
        let mut trace = KnobTrace::default();
        let mut report = [0; 24];
        trace.push(1, 0, 1, 0);
        trace.write(2, &mut report);
        assert_eq!(&report[..6], b"NK1\0\0\0");
        for n in 3..10 {
            trace.push(n, 2, 1, 1);
        }
        trace.push(10, 0, 0, 2);
        trace.write(12, &mut report);
        assert_eq!(&report[..9], b"NK1\x08\0\x06\x05\0\x13");
        assert_eq!(&report[21..], &[10, 0, 4]);
        let previous = report;
        trace.write(16, &mut report);
        assert_eq!(previous, report);
        trace.push(900, 0, 0, 0);
        trace.write(901, &mut report);
        assert_eq!(report[3], 8);
        assert!(report[5..].iter().all(|b| *b == 0));
    }
    #[test]
    fn wrap_and_invalid() {
        let mut trace = KnobTrace {
            sequence: u16::MAX,
            ..Default::default()
        };
        let mut report = [0; 24];
        trace.write(65535, &mut report);
        trace.push(65536, 0, 2, 1);
        trace.push(65537, 0, 1, 0);
        trace.write(65538, &mut report);
        assert_eq!(&report[..6], b"NK1\0\0\x01");
        assert_eq!(&report[21..], &[1, 0, 1]);
    }
}
