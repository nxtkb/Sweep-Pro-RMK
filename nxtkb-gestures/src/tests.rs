use super::iqs::{PACKET, SETTINGS, Sensor};
use super::*;
use Action::*;
use Output::*;

fn f(coords: &[(i32, i32)]) -> Frame {
    let mut s = Frame::default();
    for (slot, &(x, y)) in s.slots.iter_mut().zip(coords) {
        *slot = Some(Point(x, y))
    }
    s
}
fn one(x: i32) -> Frame {
    f(&[(x, 800)])
}
fn two(x: i32, y: i32) -> Frame {
    f(&[(x, y), (x + 200, y + 250)])
}
fn three(x: i32, y: i32, span: i32) -> Frame {
    f(&[(x - span, y - span), (x + span, y - span), (x, y + span)])
}
fn up() -> Frame {
    Frame::default()
}
fn lift(tap: bool) -> Frame {
    Frame {
        tap,
        two_tap: !tap,
        ..up()
    }
}
fn scroll(mut s: Frame, x: i32, y: i32) -> Frame {
    s.relative = Point(x, y);
    s.scroll = true;
    s
}
fn sensor(id: u8) -> Sensor {
    Sensor::detect([0, id, 0, 15], [0; 4]).unwrap()
}
fn packet(coords: &[(u16, u16)]) -> [u8; PACKET] {
    let mut b = [0; PACKET];
    b[5] = coords.len() as u8;
    for (slot, (x, y)) in b[10..].chunks_exact_mut(7).zip(coords) {
        slot[..2].copy_from_slice(&x.to_be_bytes());
        slot[2..4].copy_from_slice(&y.to_be_bytes());
        slot[5] = 55
    }
    b
}
#[test]
fn enable_only_required_gestures() {
    assert!(SETTINGS.contains(&&[6, 0xb7, 3, 3][..]));
    assert!(SETTINGS.contains(&&[6, 0xbd, 0, 250][..]));
    assert!(SETTINGS.contains(&&[6, 0x69, 4][..]));
    assert!(Sensor::detect([0, 42, 0, 15], [0; 4]).is_none());
}
#[test]
fn both_models_and_custom_resolution() {
    for (mut s, x, y) in [
        (sensor(40), 1024, 1536),
        (sensor(58), 896, 1024),
        (
            Sensor::detect([0, 40, 0, 15], [4, 0, 2, 0]).unwrap(),
            256,
            512,
        ),
    ] {
        let d = s.decode(&packet(&[(x, y)]));
        assert!(!d.invalid);
        assert_eq!(d.slots[0], Some(Point(1024, 1536)))
    }
}
#[test]
fn raw_release_bytes_drive_single_tap() {
    let mut s = sensor(40);
    let mut g = Gestures::default();
    g.update(0, s.decode(&packet(&[(500, 900)])));
    let mut b = packet(&[]);
    b[1] = 1;
    assert_eq!(g.update(12, s.decode(&b)), Some(Click(Left)));
    assert_eq!(g.update(13, s.decode(&b)), None);
}
#[test]
fn no_software_click_without_chip_flag() {
    let mut g = Gestures::default();
    g.update(0, one(500));
    assert_eq!(g.update(40, up()), None);
    g.update(55, two(200, 600));
    assert_eq!(g.update(115, up()), None)
}
#[test]
fn two_finger_tap_separate_lifts() {
    let mut s = sensor(40);
    let mut g = Gestures::default();
    g.update(0, one(400));
    g.update(24, two(400, 800));
    assert_eq!(g.update(60, one(400)), None);
    let mut b = packet(&[]);
    b[2] = 1;
    assert_eq!(g.update(80, s.decode(&b)), Some(Click(Right)));
    assert_eq!(g.update(90, up()), None)
}
#[test]
fn hardware_hold_and_release() {
    let mut g = Gestures::default();
    let mut s = sensor(40);
    g.update(0, one(500));
    assert_eq!(g.update(250, one(500)), None);
    let mut b = packet(&[(500, 800)]);
    b[1] = 2;
    assert_eq!(g.update(440, s.decode(&b)), Some(DragStart(0, 0)));
    assert_eq!(g.update(450, one(520)), Some(Move(20, 0)));
    assert_eq!(g.update(510, lift(true)), Some(Release));
    assert_eq!(g.update(530, up()), None);
}
fn armed() -> Gestures {
    let mut g = Gestures::default();
    g.update(0, one(500));
    g.update(10, lift(true));
    g
}
#[test]
fn tap_drag_boundaries_and_regular_double_click() {
    let mut g = armed();
    assert_eq!(g.update(250, one(740)), None);
    assert_eq!(g.update(260, one(771)), None);
    assert_eq!(g.update(270, one(772)), Some(DragStart(32, 0)));
    assert_eq!(g.update(280, one(777)), Some(Move(5, 0)));
    assert_eq!(g.update(290, up()), Some(Release));
    let mut g = armed();
    g.update(80, one(515));
    assert_eq!(g.update(120, lift(true)), Some(Click(Left)));
}
#[test]
fn far_or_late_recontact_is_not_drag() {
    for (time, x) in [(251, 500), (125, 741)] {
        let mut g = armed();
        g.update(time, one(x));
        assert_eq!(
            g.update(
                time + 30,
                Frame {
                    relative: Point(40, 0),
                    ..one(x + 40)
                }
            ),
            Some(Move(20, 0))
        )
    }
}
#[test]
fn drag_cancel_never_becomes_another_click() {
    for bad in [
        two(520, 800),
        Frame {
            invalid: true,
            ..one(520)
        },
    ] {
        let mut g = armed();
        g.update(80, one(500));
        assert_eq!(g.update(110, one(540)), Some(DragStart(40, 0)));
        assert_eq!(g.update(130, bad), Some(Release));
        assert_eq!(g.update(160, lift(false)), None)
    }
}
#[test]
fn cursor_half_speed_and_independent_signed_residues() {
    let mut g = Gestures::default();
    g.update(0, one(400));
    let step = Frame {
        relative: Point(-1, 1),
        ..one(399)
    };
    assert_eq!(g.update(10, step), None);
    assert_eq!(g.update(20, step), Some(Move(-1, 1)));
    g.update(30, step);
    g.update(40, up());
    g.update(50, one(400));
    assert_eq!(g.update(60, step), None)
}
#[test]
fn scroll_signed_packet_and_axis_carry() {
    let mut g = Gestures::default();
    let mut s = sensor(40);
    let mut b = packet(&[(500, 500), (600, 700)]);
    b[2] = 2;
    b[6..8].copy_from_slice(&(-16i16).to_be_bytes());
    assert_eq!(g.update(0, s.decode(&b)), None);
    assert_eq!(g.update(20, s.decode(&b)), Some(Scroll(-1, 0)));
    assert_eq!(
        g.update(40, scroll(two(500, 600), 0, 64)),
        Some(Scroll(0, 2))
    );
    assert_eq!(g.update(60, lift(false)), None)
}
#[test]
fn edge_consumes_scroll_and_only_reports_on_last_lift() {
    let mut g = Gestures::default();
    assert_eq!(g.update(0, two(1800, 700)), None);
    assert_eq!(g.update(40, scroll(two(1450, 700), -350, 0)), None);
    assert_eq!(g.update(65, one(1450)), None);
    assert_eq!(g.update(70, lift(false)), Some(Click(Edge)));
    assert_eq!(g.update(80, up()), None)
}
#[test]
fn edge_timeout_vertical_motion_and_central_scroll() {
    for (x, y, t) in [(1800, 900, 60), (1800, 700, 451), (1100, 700, 50)] {
        let mut g = Gestures::default();
        g.update(0, two(x, 700));
        let out = g.update(
            t,
            scroll(two(x - if y == 900 { 0 } else { 350 }, y), -64, 0),
        );
        assert_eq!(out, Some(Scroll(-2, 0)));
        assert_eq!(g.update(t + 10, up()), None)
    }
}
#[test]
fn lookup_time_distance_and_lift_order() {
    for (d, t, expected) in [
        (24, 220, Some(Click(Lookup))),
        (25, 220, None),
        (0, 221, None),
    ] {
        let mut g = Gestures::default();
        g.update(0, three(800, 800, 200));
        g.update(22, three(800 + d, 800, 200));
        g.update(70, f(&[(600 + d, 600), (1000 + d, 600)]));
        assert_eq!(g.update(t, lift(false)), expected)
    }
}
#[test]
fn swipe_all_directions_latch_until_lift() {
    for (x, y, a) in [
        (0, -40, Up),
        (0, 40, Down),
        (-40, 0, SwipeLeft),
        (40, 0, SwipeRight),
    ] {
        let mut g = Gestures::default();
        g.update(0, three(800, 800, 200));
        assert_eq!(g.update(60, three(800 + x, 800 + y, 200)), None);
        assert_eq!(g.update(80, three(800 - x, 800 - y, 200)), None);
        assert_eq!(g.update(120, up()), Some(Click(a)));
        assert_eq!(g.update(125, up()), None)
    }
}
#[test]
fn swipe_return_not_lookup_and_translation_not_pinch() {
    let mut g = Gestures::default();
    g.update(0, three(800, 800, 200));
    g.update(20, three(820, 800, 200));
    g.update(40, three(800, 800, 200));
    assert_eq!(g.update(60, up()), None);
    g.update(70, three(800, 800, 200));
    for t in [95, 110] {
        g.update(t, three(1100, 800, 140));
    }
    assert_eq!(g.update(130, up()), Some(Click(SwipeRight)))
}
#[test]
fn pinch_needs_two_scans_and_overrides_pending_swipe() {
    for (span, want) in [(130, Click(Close)), (300, Open)] {
        let mut g = Gestures::default();
        g.update(0, three(800, 800, 200));
        g.update(20, three(850, 800, 200));
        for t in [45, 70] {
            assert_eq!(g.update(t, three(800, 800, span)), None);
        }
        assert_eq!(g.update(95, up()), Some(want))
    }
    let mut g = Gestures::default();
    g.update(0, three(800, 800, 200));
    g.update(45, three(800, 800, 130));
    assert_eq!(g.update(60, up()), None)
}
#[test]
fn recover_brief_gap_only_for_same_near_slots() {
    for (delay, want) in [(80, Some(Click(Close))), (81, None)] {
        let mut g = Gestures::default();
        g.update(0, three(800, 800, 200));
        g.update(20, f(&[(600, 600), (1000, 600)]));
        g.update(20 + delay, three(800, 800, 140));
        g.update(35 + delay, three(800, 800, 130));
        assert_eq!(g.update(70 + delay, up()), want)
    }
}
#[test]
fn palm_reset_bad_packets_and_extra_fingers_cancel() {
    let mut s = sensor(40);
    for (i, v) in [(3, 128), (4, 2), (4, 4), (5, 3)] {
        let mut b = packet(&[(100, 100)]);
        b[i] = v;
        assert!(s.decode(&b).invalid)
    }
    assert!(s.decode(&packet(&[(2049, 0)])).invalid);
    let mut g = Gestures::default();
    g.update(0, three(800, 800, 200));
    g.update(30, f(&[(100, 100), (500, 100), (300, 500), (800, 800)]));
    assert_eq!(g.update(60, up()), None);
}
#[test]
fn slot_swap_cannot_trigger_or_jump() {
    let mut g = Gestures::default();
    let mut changed = three(800, 800, 200);
    g.update(0, changed);
    changed.slots.swap(1, 4);
    g.update(20, changed);
    assert_eq!(g.update(40, up()), None);
    let mut p = one(500);
    g.update(50, p);
    p.slots.swap(0, 4);
    p.relative = Point(600, 100);
    assert_eq!(g.update(60, p), None);
    assert_eq!(g.update(80, lift(true)), None);
}

#[test]
fn tps43_slow_motion_keeps_fractions_and_drops_them_on_lift() {
    let mut s = sensor(58);
    let mut b = packet(&[(500, 500), (700, 800)]);
    b[2] = 2;
    b[6..8].copy_from_slice(&1i16.to_be_bytes());
    b[8..10].copy_from_slice(&(-1i16).to_be_bytes());
    let (mut x, mut y) = (0, 0);
    for _ in 0..14 {
        let Point(dx, dy) = s.decode(&b).relative;
        x += dx;
        y += dy;
    }
    assert_eq!((x, y), (16, -21));
    s.decode(&b);
    s.decode(&packet(&[]));
    assert_eq!(s.decode(&b).relative, Point(1, -1));
}
#[test]
fn extension_receives_frames_and_final_decisions() {
    #[derive(Default)]
    struct Observer(u8, Option<Output>);
    impl Extension for Observer {
        fn observe(&mut self, _: u64, _: &Frame, d: Option<Output>) {
            self.0 += 1;
            self.1 = d
        }
    }
    let mut o = Observer::default();
    let mut g = Gestures::default();
    g.process(0, two(500, 800), &mut o);
    let out = g.process(42, lift(false), &mut o);
    assert_eq!((o.0, o.1, out), (2, Some(Click(Right)), Some(Click(Right))));
}

#[test]
fn mixed_sessions_cannot_commit_two_actions() {
    for x in [500, 1800] {
        let mut g = Gestures::default();
        g.update(0, two(x, 700));
        g.update(45, scroll(two(x - 320, 700), -320, 0));
        g.update(60, three(800, 800, 200));
        g.update(95, three(860, 800, 200));
        assert_eq!(g.update(125, up()), None)
    }
    let mut g = Gestures::default();
    g.update(0, two(1800, 700));
    let mut next = two(1400, 700);
    next.slots.swap(1, 2);
    g.update(25, next);
    assert_eq!(g.update(100, up()), None)
}

#[test]
fn synthetic_sequences_balance_every_drag() {
    let mut g = Gestures::default();
    let mut held = false;
    let mut seed = 12345678u32;
    let mut starts = 0;
    let mut clicks = 0;
    for t in 0..50000u64 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let input = match seed >> 28 {
            0 => Frame {
                invalid: true,
                ..up()
            },
            1 | 2 => one(500),
            3 | 4 => Frame {
                hold: true,
                ..one(550)
            },
            5 => two(1600, 900),
            6 => scroll(two(1250, 900), -350, 0),
            7 => three(700, 700, 200),
            8 => three(700, 850, 200),
            9 => three(750, 750, 120),
            10 => lift(false),
            11 | 12 => lift(true),
            _ => up(),
        };
        match g.update(t * 12, input) {
            Some(DragStart(..)) => {
                assert!(!held);
                held = true;
                starts += 1
            }
            Some(Release) => {
                assert!(held);
                held = false
            }
            Some(Click(_)) => {
                assert!(!held);
                clicks += 1
            }
            Some(Scroll(..)) => assert!(!held),
            _ => {}
        }
    }
    assert_eq!(g.cancel(), held.then_some(Release));
    assert!(starts > 100 && clicks > 100);
}
