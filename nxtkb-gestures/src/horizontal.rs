// Fallback for a missing or sub-tick IQS pan. Native ticks have first refusal.
// Once coordinates take over, never add a delayed chip report to the stroke.
use super::Point;

#[derive(Default)]
pub(super) struct Horizontal {
    origin: Option<[Point; 2]>,
    previous: Option<[Point; 2]>,
    samples: u8,
    pub(super) active: bool,
}

impl Horizontal {
    pub fn sample(&mut self, pair: [Point; 2]) {
        self.origin.get_or_insert(pair);
        self.samples = self.samples.saturating_add(1);
    }
    pub fn claim(&mut self, pair: [Point; 2]) -> i32 {
        let Some([p, q]) = self.origin else { return 0 };
        let [a, b] = pair;
        let u = a.delta(p);
        let v = b.delta(q);
        let dx = (u.0 + v.0) / 2;
        // Require two independent, predominantly horizontal tracks.
        if self.samples < 3
            || dx.abs() < 60
            || u.0.signum() != v.0.signum()
            || u.0.abs().min(v.0.abs()) * 2 < dx.abs()
            || u.1.abs() + v.1.abs() >= dx.abs()
        {
            return 0;
        }
        self.active = true;
        self.previous = Some(pair);
        dx.signum()
    }
    pub fn delta(&mut self, pair: [Point; 2]) -> i32 {
        let Some([p, q]) = self.previous.replace(pair) else {
            return 0;
        };
        let x = pair[0].0 - p.0;
        let y = pair[1].0 - q.0;
        // Rebase on a slot jump without replaying it.
        if (x - y).abs() > 128 || x * y < 0 {
            return 0;
        }
        (x + y) / 2
    }
}
