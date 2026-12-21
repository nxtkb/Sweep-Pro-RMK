// A bounded diagnostic stream. Coalesce motion only, never a contact or decision change.
use nxtkb_gestures::{Action, Frame, HEIGHT, Output, PairReason, TapReason, WIDTH};
use rmk::split::pad_trace;
#[derive(Default)]
pub struct Trace {
    pub session: u8,
    seq: u8,
    last: u64,
    mask: u8,
    code: u8,
    prior: Frame,
    invalid: bool,
    smart: Option<u64>,
    scroll: ScrollEvidence,
}
fn outcome(out: Output) -> u8 {
    match out {
        Output::Move(..) => 1,
        Output::Scroll(x, y) => {
            if x.abs_diff(0) > y.abs_diff(0) {
                2
            } else {
                3
            }
        }
        Output::DragStart(..) => 4,
        Output::Click(a) => match a {
            Action::Left => 5,
            Action::Right => 6,
            Action::Lookup => 7,
            Action::Up => 8,
            Action::Down => 9,
            Action::SwipeLeft => 10,
            Action::SwipeRight => 11,
            Action::ThreeHold => 12,
            Action::Edge => 13,
        },
        Output::Shortcut(11) => 14,
        Output::Shortcut(12) => 15,
        Output::Shortcut(13) => 16,
        _ => 0,
    }
}
pub fn rejection(pair: Option<PairReason>, tap: Option<TapReason>, blocked: bool) -> u8 {
    if blocked {
        return 24;
    }
    match pair {
        Some(PairReason::Invalid) => 23,
        Some(PairReason::Timeout) => 20,
        Some(PairReason::Motion) => 21,
        Some(_) => 22,
        None => match tap {
            Some(TapReason::TooShort) => 19,
            Some(TapReason::Timeout) => 20,
            Some(TapReason::Offset | TapReason::Motion) => 21,
            Some(TapReason::Invalid) => 23,
            Some(TapReason::Disabled) => 25,
            Some(TapReason::Recovery) => 26,
            _ => 22,
        },
    }
}
// Only the all-up frame has ten unused position bytes. Older clients
// ignore them because the slot mask is zero. Accumulate before coalescing.
#[derive(Default)]
struct ScrollEvidence {
    flags: u8,
    pairs: u8,
    x: u16,
    y: u16,
    h: u8,
    v: u8,
}

impl Trace {
    pub fn scroll_source(&mut self, horizontal: bool, vertical: bool, watching_edge: bool) {
        self.scroll.flags |=
            ((horizontal as u8) << 1) | ((vertical as u8) << 2) | ((watching_edge as u8) << 3);
    }
    pub fn hold(&mut self, now: u64, out: Output, c: &[u8; 16]) {
        self.observe(now, self.prior, Some(out), 22, c)
    }
    pub fn observe(&mut self, now: u64, f: Frame, out: Option<Output>, reason: u8, c: &[u8; 16]) {
        let mask = f
            .slots
            .iter()
            .enumerate()
            .fold(0u8, |m, (i, p)| m | ((p.is_some() as u8) << i));
        let first = self.mask == 0;
        let end = mask == 0;
        if first && end && !f.invalid {
            return;
        }
        if first {
            self.code = 0;
            self.invalid = false;
        }
        let stats = &mut self.scroll;
        if mask.count_ones() == 2 {
            stats.pairs = stats.pairs.saturating_add(1);
            if f.scroll {
                stats.flags |= 1;
                let mut x = f.relative.0.unsigned_abs().min(65535) as u16;
                let mut y = f.relative.1.unsigned_abs().min(65535) as u16;
                if c[7] & 1 != 0 {
                    core::mem::swap(&mut x, &mut y);
                }
                stats.x = stats.x.saturating_add(x);
                stats.y = stats.y.saturating_add(y);
            }
        }
        if let Some(Output::Scroll(x, y)) = out {
            stats.h = stats.h.saturating_add(x.unsigned_abs().min(255) as u8);
            stats.v = stats.v.saturating_add(y.unsigned_abs().min(255) as u8);
        }
        let old = self.code;
        let mut code = out.map(outcome).unwrap_or(0);
        if code == 6 && c[1] & 4 != 0 {
            if self.smart.take().is_some_and(|t| now < t) {
                code = 16
            } else {
                self.smart = Some(now + 300)
            }
        }
        if code != 0 && !(self.code == 4 && code == 1) {
            self.code = code;
        }
        self.prior = f;
        if !first
            && !end
            && mask == self.mask
            && old == self.code
            && !f.invalid
            && now - self.last < 40
        {
            return;
        }
        self.invalid |= f.invalid;
        self.last = now;
        self.mask = mask;
        self.seq = self.seq.wrapping_add(1);
        let mut buf = [0u8; 16];
        buf[0] = self.session;
        buf[1] = self.seq;
        buf[2] = mask | ((first as u8) << 5) | ((end as u8) << 6) | ((self.invalid as u8) << 7);
        buf[3] = if end && self.code == 0 {
            if c[0] & 1 == 0 { 25 } else { reason }
        } else {
            self.code
        };
        buf[4..6].copy_from_slice(&(now as u16).to_le_bytes());
        for (i, p) in f.slots.iter().enumerate() {
            if let Some(p) = p {
                let mut x = (p.0.clamp(0, WIDTH) * 255 / WIDTH) as u8;
                let mut y = (p.1.clamp(0, HEIGHT) * 255 / HEIGHT) as u8;
                for _ in 0..c[7] {
                    (x, y) = (255 - y, x)
                }
                buf[6 + 2 * i] = x;
                buf[7 + 2 * i] = y;
            }
        }
        if end {
            let s = core::mem::take(&mut self.scroll);
            buf[6..10].copy_from_slice(&[0xa3, 33, s.flags, s.pairs]);
            buf[10..12].copy_from_slice(&s.x.to_le_bytes());
            buf[12..14].copy_from_slice(&s.y.to_le_bytes());
            buf[14] = s.h;
            buf[15] = s.v;
        }
        pad_trace::send(buf);
    }
}
