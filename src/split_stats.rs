//! RAM-only counters since boot. Each category counts a contact at most once.
//! gap80/rebase60 can overlap; merge350 requires a real vertical decision.
use nxtkb_gestures::{Action, Output};

#[derive(Default, Clone, Copy)]
pub struct Contact {
    pub triple: bool,
    pub gap80: bool,
    pub rebase60: bool,
    pub four_plus: bool,
}

impl Contact {
    pub fn observe(&mut self, fingers: u8, invalid: bool, (short, rebase): (bool, bool)) {
        self.triple |= !invalid && fingers == 3;
        self.four_plus |= !invalid && matches!(fingers, 4 | 5);
        self.gap80 |= short;
        self.rebase60 |= rebase;
    }
}

pub fn vertical(decision: Option<Output>) -> bool {
    matches!(decision, Some(Output::Click(Action::Up | Action::Down)))
}

#[derive(Clone, Copy)]
pub struct Totals {
    pub triple: u32,
    pub up: u32,
    pub down: u32,
    pub gap80: u32,
    pub rebase60: u32,
    pub merge350: u32,
    pub vertical_assisted: u32,
    pub four_plus: u32,
}

impl Totals {
    pub const ZERO: Self = Self {
        triple: 0, up: 0, down: 0, gap80: 0, rebase60: 0, merge350: 0,
        vertical_assisted: 0, four_plus: 0,
    };

    pub fn record(&mut self, c: Contact, merged: bool, decision: Option<Output>) {
        self.triple += c.triple as u32;
        self.four_plus += c.four_plus as u32;
        self.gap80 += c.gap80 as u32;
        self.rebase60 += c.rebase60 as u32;
        match decision {
            Some(Output::Click(Action::Up)) => self.up += 1,
            Some(Output::Click(Action::Down)) => self.down += 1,
            _ => return,
        }
        self.merge350 += merged as u32;
        self.vertical_assisted += (c.gap80 || c.rebase60 || merged) as u32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_samples_and_overlapping_recoveries_count_once() {
        let mut t = Totals::ZERO;
        let mut contact = Contact::default();
        contact.observe(3, false, (false, false));
        for _ in 0..8 {
            contact.observe(3, false, (true, true));
        }
        let decision = Some(Output::Click(Action::Down));
        assert!(vertical(decision));
        t.record(contact, true, decision);
        assert_eq!((t.triple, t.gap80, t.rebase60, t.merge350, t.down, t.vertical_assisted),
                   (1, 1, 1, 1, 1, 1));
        t.record(Contact::default(), true, None);
        assert_eq!(t.merge350, 1);
    }

    #[test]
    fn extra_contacts_ignore_invalid_scans_and_count_once_per_lift() {
        let mut t = Totals::ZERO;
        for (count, invalid) in [(4, true), (4, false), (5, false), (2, false)] {
            let mut contact = Contact::default();
            for _ in 0..5 { contact.observe(count, invalid, (false, false)); }
            t.record(contact, false, None);
        }
        assert_eq!((t.four_plus, t.triple, t.vertical_assisted), (2, 0, 0));
    }
}
