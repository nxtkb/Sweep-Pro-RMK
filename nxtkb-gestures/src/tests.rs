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
fn software_assist_only_for_single_finger() {
    let mut g = Gestures::default();
    g.update(0, one(500));
    assert_eq!(g.update(40, up()), Some(Click(Left)));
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
    assert_eq!(
        g.update(
            450,
            Frame {
                relative: Point(10, 0),
                ..one(520)
            }
        ),
        Some(Move(10, 0))
    );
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
    assert_eq!(g.update(260, one(754)), None);
    assert_eq!(
        g.update(
            270,
            Frame {
                relative: Point(1, 0),
                ..one(756)
            }
        ),
        Some(DragStart(1, 0))
    );
    assert_eq!(
        g.update(
            280,
            Frame {
                relative: Point(5, 0),
                ..one(766)
            }
        ),
        Some(Move(5, 0))
    );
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
            Some(Move(40, 0))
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
        assert_eq!(
            g.update(
                110,
                Frame {
                    relative: Point(20, 0),
                    ..one(540)
                }
            ),
            Some(DragStart(20, 0))
        );
        assert_eq!(g.update(130, bad), Some(Release));
        assert_eq!(g.update(160, lift(false)), None)
    }
}
#[test]
fn cursor_half_speed_and_independent_signed_residues() {
    let mut cfg = CFG;
    cfg[2] = 25;
    let mut g = Gestures::default();
    g.update(0, one(400));
    let step = Frame {
        relative: Point(-1, 1),
        ..one(399)
    };
    assert_eq!(g.tuned(10, step, &cfg), None);
    assert_eq!(g.tuned(20, step, &cfg), Some(Move(-1, 1)));
    g.tuned(30, step, &cfg);
    g.update(40, up());
    g.update(50, one(400));
    assert_eq!(g.tuned(60, step, &cfg), None)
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
        Some(Scroll(0, 1))
    );
    assert_eq!(g.update(60, lift(false)), None)
}
#[test]
fn edge_consumes_scroll_and_only_reports_on_last_lift() {
    let mut g = Gestures::default();
    assert_eq!(g.update(0, two(48, 700)), None);
    assert_eq!(g.update(40, scroll(two(398, 700), 350, 0)), None);
    assert_eq!(g.update(65, one(398)), None);
    assert_eq!(g.update(70, lift(false)), Some(Click(Edge)));
    assert_eq!(g.update(80, up()), None)
}
#[test]
fn edge_timeout_vertical_motion_and_central_scroll() {
    for (x, y, t) in [(48, 900, 60), (48, 700, 551), (1100, 700, 50)] {
        let mut g = Gestures::default();
        g.update(0, two(x, 700));
        let out = g.update(t, scroll(two(x + if y == 900 { 0 } else { 350 }, y), 64, 0));
        assert_eq!(out, Some(Scroll(2, 0)));
        assert_eq!(g.update(t + 10, up()), None)
    }
}
#[test]
fn right_edge_swipe_is_ordinary_scroll() {
    let mut g = Gestures::default();
    g.update(0, two(1800, 700));
    assert_eq!(
        g.update(40, scroll(two(1450, 700), -64, 0)),
        Some(Scroll(-2, 0))
    );
    assert_eq!(g.update(70, up()), None);
}
#[test]
fn left_edge_requires_inward_motion_and_accepts_either_slot_order() {
    for dx in [-30, 350] {
        let mut g = Gestures::default();
        g.update(0, f(&[(248, 700), (48, 950)]));
        g.update(50, f(&[(248 + dx, 700), (48 + dx, 950)]));
        assert_eq!(g.update(80, up()), (dx > 0).then_some(Click(Edge)));
    }
}
#[test]
fn three_finger_lift_without_swipe_is_silent() {
    for (d, t, expected) in [
        (24, 220, None),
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
fn swipe_return_not_tap_and_translation_not_pinch() {
    let mut g = Gestures::default();
    g.update(0, three(800, 800, 200));
    g.update(20, three(830, 800, 200));
    g.update(40, three(800, 800, 200));
    assert_eq!(g.update(60, up()), None);
    g.update(70, three(800, 800, 200));
    for t in [95, 110] {
        g.update(t, three(1100, 800, 140));
    }
    assert_eq!(g.update(130, up()), Some(Click(SwipeRight)))
}
#[test]
fn retired_pinch_and_spread_do_not_override_swipes() {
    for span in [130, 300] {
        let mut g = Gestures::default();
        g.update(0, three(800, 800, 200));
        g.update(20, three(850, 800, 200));
        for t in [45, 70] {
            assert_eq!(g.update(t, three(800, 800, span)), None);
        }
        assert_eq!(g.update(95, up()), Some(Click(SwipeRight)))
    }
    let mut g = Gestures::default();
    g.update(0, three(800, 800, 200));
    g.update(45, three(800, 800, 130));
    assert_eq!(g.update(60, up()), None)
}
#[test]
fn recover_brief_gap_only_for_same_near_slots() {
    for (delay, want) in [(80, Some(Click(SwipeRight))), (81, None)] {
        let mut g = Gestures::default();
        g.update(0, three(800, 800, 200));
        g.update(20, f(&[(600, 600), (1000, 600)]));
        g.update(20 + delay, three(860, 800, 200));
        g.update(35 + delay, three(890, 800, 200));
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

const CFG: [u8; 16] = [245, 0, 50, 50, 50, 50, 2, 0, 40, 250, 0, 12, 60, 0, 50, 1];
#[test]
fn live_speed_rotation_and_disabling() {
    let mut g = Gestures::default();
    let mut c = CFG;
    g.tuned(0, one(500), &c);
    let mut frame = one(510);
    frame.relative = Point(10, 0);
    assert_eq!(g.tuned(10, frame, &c), Some(Move(10, 0)));
    c[2] = 100;
    c[7] = 1;
    assert_eq!(g.tuned(20, frame, &c), Some(Move(0, 20)));
    c[0] &= !1;
    assert_eq!(g.tuned(30, frame, &c), None);
}
#[test]
fn live_axis_inversion_and_zoom() {
    let mut g = Gestures::default();
    let mut c = CFG;
    c[0] &= !64;
    c[3] = 100;
    let mut frame = two(350, 800);
    frame.relative = Point(34, 64);
    frame.scroll = true;
    assert_eq!(g.tuned(0, frame, &c), Some(Scroll(0, -1)));
    g.tuned(5, up(), &c);
    c[1] = 2;
    g.tuned(15, pair(300, 800), &c);
    assert_eq!(g.tuned(20, pair(270, 830), &c), None);
    assert_eq!(g.tuned(25, pair(240, 860), &c), None);
    assert_eq!(g.tuned(30, pair(210, 890), &c), Some(Shortcut(11)));
    assert_eq!(g.tuned(35, lift(false), &c), None);
}
#[test]
fn live_lock_release_and_time_limit() {
    let mut g = Gestures::default();
    let mut c = CFG;
    c[0] |= 8;
    let mut frame = one(500);
    frame.hold = true;
    assert_eq!(g.tuned(0, frame, &c), Some(DragStart(0, 0)));
    assert_eq!(g.tuned(400, up(), &c), None);
    g.tuned(500, one(600), &c);
    assert_eq!(g.tuned(550, lift(true), &c), Some(Release));
    c[9] = 80;
    g.tuned(600, one(500), &c);
    assert_eq!(g.tuned(720, lift(true), &c), None);
}

#[test]
fn single_glitch_must_not_freeze_until_lift() {
    for bad in [true, false] {
        let mut g = Gestures::default();
        let mut sample = one(500);
        sample.relative = Point(10, 0);
        g.tuned(0, sample, &CFG);
        assert_eq!(g.tuned(10, sample, &CFG), Some(Move(10, 0)));
        sample.invalid = bad;
        if !bad {
            sample.slots.swap(0, 3)
        }
        assert_eq!(g.tuned(20, sample, &CFG), None);
        sample.invalid = false;
        let mut resumed = false;
        for i in 3..50 {
            let p = sample.slots.iter_mut().flatten().next().unwrap();
            p.0 += 10;
            resumed |= g.tuned(i * 10, sample, &CFG) == Some(Move(10, 0));
        }
        assert!(resumed, "no cursor motion in 470 ms after invalid={bad}");
        assert_eq!(g.tuned(501, lift(true), &CFG), None);
    }
}

#[test]
fn recovery_cannot_click_drag_or_resume_a_palm() {
    for palm in [true, false] {
        let mut g = Gestures::default();
        g.tuned(0, one(500), &CFG);
        if palm {
            g.tuned(9, f(&[(1, 2), (3, 4), (5, 6), (7, 8)]), &CFG);
        }
        g.tuned(
            10,
            Frame {
                invalid: true,
                ..one(510)
            },
            &CFG,
        );
        for i in 2..10 {
            let mut v = one(500 + i * 5);
            v.hold = true;
            v.relative = Point(6, 0);
            let out = g.tuned(i as u64 * 10, v, &CFG);
            assert_eq!(
                out,
                if palm || i < 5 {
                    None
                } else {
                    Some(Move(6, 0))
                }
            );
        }
        assert_eq!(g.tuned(105, lift(true), &CFG), None);
    }
}
#[test]
fn early_bad_frame_or_reinit_then_37_good_frames() {
    for setup in 0..3 {
        let mut g = Gestures::default();
        match setup {
            0 => {
                g.tuned(
                    0,
                    Frame {
                        invalid: true,
                        ..one(400)
                    },
                    &CFG,
                );
            }
            1 => {
                g.cancel();
            }
            _ => {
                g.tuned(
                    0,
                    Frame {
                        invalid: true,
                        ..two(350, 500)
                    },
                    &CFG,
                );
            }
        }
        let mut moves = 0;
        for i in 1..=37 {
            let mut f = one(400 + i * 6);
            if i > 4 {
                f.relative = Point(6, 0)
            }
            match g.tuned(i as u64 * 13, f, &CFG) {
                Some(Move(6, 0)) => moves += 1,
                None => {}
                other => panic!("{other:?}"),
            }
        }
        assert!(moves >= 24, "setup {setup} yielded only {moves} moves");
        assert_eq!(g.tuned(500, lift(true), &CFG), None);
    }
}

#[test]
fn ati_history_does_not_discard_motion() {
    for status in [8, 16, 24, 32, 64, 120] {
        let mut sensor = Sensor::detect([0, 40, 0, 15], [4, 0, 3, 0]).unwrap();
        let mut g = Gestures::default();
        let mut delivered = 0;
        for i in 0..63 {
            let mut b = packet(&[(200 + 2 * (i.min(60) / 2), 500)]);
            b[3] = status;
            if i > 0 && i <= 60 && i % 2 == 0 {
                b[4] = 1;
                b[7] = 2;
            }
            if let Some(Move(..)) = g.tuned(i as u64 * 14, sensor.decode(&b), &CFG) {
                delivered += 1
            }
        }
        assert_eq!(delivered, 30);
        let mut b = packet(&[(300, 500)]);
        b[3] = status;
        b[4] = 3;
        assert!(sensor.decode(&b).invalid);
        b[4] = 1;
        b[5] = 2;
        assert!(sensor.decode(&b).invalid);
        b[5] = 1;
        b[10] = 20;
        assert!(sensor.decode(&b).invalid);
    }
}

fn native(x: u16, y: u16, dx: i16, dy: i16) -> [u8; PACKET] {
    let mut b = packet(&[(x, y)]);
    b[4] = 1;
    b[6..8].copy_from_slice(&dx.to_be_bytes());
    b[8..10].copy_from_slice(&dy.to_be_bytes());
    b
}
#[test]
fn zmk_event_and_filter_settings() {
    for v in [
        &[6, 0x37, 5][..],
        &[6, 0x72, 5],
        &[5, 0x8e, 0x60, 7],
        &[6, 0x32, 11],
    ] {
        assert!(SETTINGS.contains(&v));
    }
    assert!(!SETTINGS.iter().any(|v| v[..2] == [6, 0x6e]));
}
#[test]
fn r8_spikes_have_no_cursor_effect() {
    for ys in [
        [500, 501, 524, 502, 503, 504],
        [500, 501, 577, 502, 503, 504],
        [500, 501, 577, 630, 631, 632],
        [500, 501, 577, 577, 502, 503],
        [500, 501, 577, 630, 502, 503],
    ] {
        let mut s = sensor(40);
        let mut g = Gestures::default();
        for (i, y) in ys.into_iter().enumerate() {
            let f = s.decode(&packet(&[(700, y)]));
            assert!(!f.invalid);
            assert_eq!(g.tuned(i as u64 * 12, f, &CFG), None);
        }
    }
}
#[test]
fn no_stale_replay_or_duplicate() {
    let mut s = sensor(40);
    let mut g = Gestures::default();
    g.tuned(0, s.decode(&packet(&[(300, 300)])), &CFG);
    for i in 1..=30 {
        let mut b = native(300 + i, 300, 5, -2);
        if i % 5 != 0 {
            b[4] = 0;
        }
        let out = g.tuned(i as u64 * 12, s.decode(&b), &CFG);
        assert_eq!(out, (i % 5 == 0).then_some(Move(5, -2)));
    }
}
#[test]
fn slow_fast_reverse_and_edge() {
    let mut s = Sensor::detect([0, 40, 0, 15], [4, 0, 3, 0]).unwrap();
    let mut g = Gestures::default();
    g.tuned(0, s.decode(&packet(&[(700, 300)])), &CFG);
    for (i, x) in [1, -1, 2, 75, 100, -120, 1].into_iter().enumerate() {
        let f = s.decode(&native(900, 300, x, -x));
        assert!(!f.invalid);
        assert_eq!(g.tuned(15 + i as u64 * 13, f, &CFG), Some(Move(x, -x)));
    }
}
#[test]
fn drag_ignores_absolute_jump() {
    let mut s = sensor(40);
    let mut g = Gestures::default();
    let mut b = packet(&[(500, 300)]);
    b[1] = 2;
    assert_eq!(g.tuned(0, s.decode(&b), &CFG), Some(DragStart(0, 0)));
    assert_eq!(g.tuned(150, s.decode(&packet(&[(500, 700)])), &CFG), None);
    assert_eq!(
        g.tuned(162, s.decode(&native(500, 301, -1, 2)), &CFG),
        Some(Move(-1, 2))
    );
    assert_eq!(g.tuned(175, up(), &CFG), Some(Release));
}
#[test]
fn malformed_relative_and_palm_rejected() {
    let mut s = sensor(40);
    for mut b in [native(300, 300, i16::MIN, 0), native(300, 300, 0, i16::MAX)] {
        assert!(s.decode(&b).invalid);
        b[4] = 3;
        b[6..10].fill(0);
        assert!(s.decode(&b).invalid);
    }
}
#[test]
fn lift_drops_stale_motion() {
    let mut s = sensor(40);
    let mut g = Gestures::default();
    g.tuned(0, s.decode(&packet(&[(0, 0)])), &CFG);
    let mut b = native(500, 700, 30, 40);
    b[5] = 0;
    assert_eq!(g.tuned(20, s.decode(&b), &CFG), None);
    assert_eq!(g.tuned(40, s.decode(&native(900, 900, 30, 40)), &CFG), None);
    assert_eq!(
        g.tuned(60, s.decode(&native(901, 900, 1, 0)), &CFG),
        Some(Move(1, 0))
    );
}
#[test]
fn impossible_both_axis_orders_rejected() {
    let mut s = Sensor::detect([0, 40, 0, 15], [4, 0, 3, 0]).unwrap();
    for (x, y) in [(900, 900), (1025, 300), (20, 1100)] {
        let f = s.decode(&native(x, y, 3, 2));
        assert!(f.invalid);
        assert_eq!(f.relative, Point(0, 0));
    }
}
#[test]
fn signed_full_range_native_precision() {
    for id in [40, 58] {
        let mut s = sensor(id);
        let mut g = Gestures::default();
        g.tuned(0, s.decode(&packet(&[(400, 500)])), &CFG);
        for i in 1..=30 {
            assert_eq!(
                g.tuned(12 * i, s.decode(&native(400, 500, -1, 1)), &CFG),
                Some(Move(-1, 1))
            );
        }
    }
}
#[test]
fn stationary_chip_with_motion_flag_still_outputs_nothing() {
    let mut s = sensor(40);
    let mut g = Gestures::default();
    for i in 0..120 {
        let y = if i % 2 == 0 { 500 } else { 577 };
        assert_eq!(g.tuned(i * 12, s.decode(&native(700, y, 0, 0)), &CFG), None);
    }
}

#[test]
fn r10_stationary_jitter_assisted_once() {
    let mut g = Gestures::default();
    let mut s = Sensor::detect([0, 40, 0, 15], [4, 0, 3, 0]).unwrap();
    for i in 0..12 {
        let b = packet(&[(if i % 2 == 0 { 300 } else { 302 }, 400)]);
        assert_eq!(g.tuned(i * 12, s.decode(&b), &CFG), None);
    }
    let r = g.tap_report(150, &up(), &CFG).unwrap();
    assert_eq!(
        (r.reason, r.trace.radius_sq, r.trace.samples),
        (TapReason::Assist, 25, 12)
    );
    assert_eq!(g.tuned(150, up(), &CFG), Some(Click(Left)));
    assert_eq!(g.tuned(152, up(), &CFG), None);
}
#[test]
fn r11_sensitivity_monotone_no_threshold_at_fifty() {
    for sens in 0..=100 {
        let mut c = CFG;
        c[5] = sens;
        for dist in 0..=81 {
            let mut g = Gestures::default();
            g.tuned(0, one(300), &c);
            g.tuned(50, one(300 + dist), &c);
            assert_eq!(
                g.tuned(100, up(), &c),
                (dist
                    <= if sens <= 50 {
                        12 + sens as i32 * 2 / 5
                    } else {
                        32 + (sens as i32 - 50) * 48 / 50
                    })
                .then_some(Click(Left))
            );
        }
    }
}
#[test]
fn r10_reject_swipe_return_and_cursor() {
    let mut g = Gestures::default();
    g.tuned(0, one(400), &CFG);
    g.tuned(40, one(450), &CFG);
    g.tuned(80, one(400), &CFG);
    assert_eq!(
        g.tap_report(120, &up(), &CFG).unwrap().reason,
        TapReason::Offset
    );
    assert_eq!(g.tuned(120, up(), &CFG), None);
    g.tuned(200, one(500), &CFG);
    assert_eq!(
        g.tuned(
            215,
            Frame {
                relative: Point(2, 0),
                ..one(502)
            },
            &CFG
        ),
        Some(Move(2, 0))
    );
    assert_eq!(
        g.tap_report(250, &up(), &CFG).unwrap().reason,
        TapReason::Motion
    );
    assert_eq!(g.tuned(250, up(), &CFG), None);
}
#[test]
fn r10_time_edges_and_native_fast_tap() {
    for (ms, chip, expected) in [
        (10, true, TapReason::Chip),
        (24, false, TapReason::TooShort),
        (25, false, TapReason::Assist),
        (250, false, TapReason::Assist),
        (251, true, TapReason::Timeout),
    ] {
        let mut g = Gestures::default();
        g.tuned(0, one(400), &CFG);
        let end = Frame { tap: chip, ..up() };
        assert_eq!(g.tap_report(ms, &end, &CFG).unwrap().reason, expected);
        assert_eq!(
            g.tuned(ms, end, &CFG),
            matches!(expected, TapReason::Chip | TapReason::Assist).then_some(Click(Left))
        );
    }
}
#[test]
fn r10_strength_and_area_follow_active_slot() {
    let mut s = sensor(40);
    let mut g = Gestures::default();
    let mut b = packet(&[(100, 100)]);
    b[14] = 1;
    b[15] = 2;
    b[16] = 4;
    b.copy_within(10..17, 24);
    b[10..17].fill(0);
    g.tuned(0, s.decode(&b), &CFG);
    b[28] = 0;
    b[30] = 5;
    g.tuned(18, s.decode(&b), &CFG);
    let r = g.tap_report(70, &up(), &CFG).unwrap();
    assert_eq!((r.trace.strength, r.trace.area), (258, 5));
}
#[test]
fn r10_software_double_tap_and_drag_release() {
    let mut g = Gestures::default();
    for t in [0, 140] {
        g.tuned(t, one(500), &CFG);
        assert_eq!(g.tuned(t + 60, up(), &CFG), Some(Click(Left)));
    }
    g.tuned(260, one(500), &CFG);
    assert_eq!(
        g.tuned(
            300,
            Frame {
                relative: Point(7, 0),
                ..one(530)
            },
            &CFG
        ),
        Some(DragStart(7, 0))
    );
    assert_eq!(g.tuned(340, up(), &CFG), Some(Release));
    assert_eq!(g.tuned(360, up(), &CFG), None);
}

#[test]
fn r11_replay_r10_offset_summaries() {
    let mut c = CFG;
    c[5] = 100;
    for (ms, n, chip, r2) in [
        (156, 12, false, 5410),
        (153, 11, true, 4273),
        (149, 12, true, 3673),
        (172, 13, false, 3529),
        (147, 12, false, 6109),
    ] {
        let mut g = Gestures::default();
        g.tuned(0, one(400), &c);
        g.single.radius_sq = r2;
        g.single.samples = n;
        let end = Frame { tap: chip, ..up() };
        let report = g.tap_report(ms, &end, &c).unwrap();
        assert_eq!(
            report.reason,
            if chip {
                TapReason::Chip
            } else {
                TapReason::Assist
            }
        );
        assert_eq!(g.tuned(ms, end, &c), Some(Click(Left)));
        assert_eq!(g.tuned(ms + 1, end, &c), None);
    }
}
#[test]
fn r11_native_tap_guard_and_motion() {
    let mut c = CFG;
    c[5] = 100;
    for (d, dx, expected) in [
        (96, 0, TapReason::Chip),
        (97, 0, TapReason::Offset),
        (1, 1, TapReason::Motion),
        (75, 3, TapReason::Motion),
    ] {
        let mut g = Gestures::default();
        g.tuned(0, one(400), &c);
        g.tuned(
            50,
            Frame {
                relative: Point(dx, 0),
                ..one(400 + d)
            },
            &c,
        );
        assert_eq!(g.tap_report(130, &lift(true), &c).unwrap().reason, expected);
        assert_eq!(
            g.tuned(130, lift(true), &c),
            (expected == TapReason::Chip).then_some(Click(Left))
        );
    }
}

fn zoom_cfg() -> [u8; 16] {
    let mut c = CFG;
    c[1] = 2;
    c
}
fn pair(x: i32, y: i32) -> Frame {
    f(&[(x, 900), (y, 900)])
}
fn scrolling_pair(mut frame: Frame) -> Frame {
    frame.scroll = true;
    frame.relative = Point(0, 64);
    frame
}
#[test]
fn zoom_rotation_is_not_spread() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    for (t, x, y) in [(0, 300, 0), (10, 240, 180), (20, 180, 240)] {
        assert_eq!(
            g.tuned(t, f(&[(600 - x, 900 - y), (600 + x, 900 + y)]), &c),
            None
        );
    }
}
#[test]
fn zoom_uneven_diagonal_scroll_stays_scroll() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    g.tuned(0, two(300, 800), &c);
    assert_eq!(
        g.tuned(10, scrolling_pair(f(&[(320, 820), (630, 1180)])), &c),
        Some(Scroll(0, 1))
    );
    assert_eq!(
        g.tuned(20, scrolling_pair(pair(200, 950)), &c),
        None
    );
}
#[test]
fn zoom_ignore_early_scroll_flag_and_lock_until_lift() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    let mut first = pair(400, 1000);
    first.scroll = true;
    assert_eq!(g.tuned(0, first, &c), None);
    for (t, d, want) in [
        (5, 24, None),
        (10, 40, None),
        (20, 90, Some(Shortcut(11))),
        (25, 68, None),
        (30, 50, None),
        (40, 0, Some(Shortcut(12))),
    ] {
        assert_eq!(
            g.tuned(t, scrolling_pair(pair(400 - d, 1000 + d)), &c),
            want
        );
    }
    assert_eq!(g.tuned(50, scrolling_pair(pair(450, 1050)), &c), None);
    assert_eq!(g.tuned(60, up(), &c), None);
    g.tuned(70, pair(400, 1000), &c);
    assert_eq!(
        g.tuned(80, scrolling_pair(pair(450, 1050)), &c),
        Some(Scroll(0, 1))
    );
}
#[test]
fn zoom_retouch_resets_span() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    g.tuned(0, pair(400, 1000), &c);
    g.tuned(10, one(400), &c);
    assert_eq!(g.tuned(20, pair(400, 1400), &c), None);
    assert_eq!(
        g.tuned(30, scrolling_pair(pair(440, 1440)), &c),
        Some(Scroll(0, 1))
    );
}
#[test]
fn zoom_single_spike_does_not_emit_shortcut() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    g.tuned(0, pair(400, 1000), &c);
    assert_eq!(g.tuned(10, pair(280, 1120), &c), None);
    assert_eq!(g.tuned(20, pair(400, 1000), &c), None);
}

#[test]
fn r12_small_pinch_both_directions() {
    for sign in [-1, 1] {
        let mut g = Gestures::default();
        let c = zoom_cfg();
        for d in 0..=80 {
            let want = if d == 80 {
                Some(Shortcut(if sign > 0 { 11 } else { 12 }))
            } else {
                None
            };
            assert_eq!(
                g.tuned(d as u64 * 8, pair(400 - d * sign, 1000 + d * sign), &c),
                want
            );
        }
    }
}
#[test]
fn r12_one_finger_starts_late() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    g.tuned(0, pair(400, 1000), &c);
    assert_eq!(g.tuned(10, pair(406, 1050), &c), None);
    assert_eq!(g.tuned(20, pair(390, 1080), &c), None);
    assert_eq!(g.tuned(30, pair(380, 1100), &c), None);
}
#[test]
fn r16_anchor_never_zooms() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    for (t, d, want) in [
        (0, 0, None),
        (10, 70, None),
        (20, 144, None),
        (30, 220, None),
        (40, 272, None),
    ] {
        assert_eq!(g.tuned(t, pair(400, 1000 + d), &c), want);
    }
}
#[test]
fn r12_chip_scroll_beats_anchor() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    g.tuned(0, pair(400, 1000), &c);
    for d in [60, 150, 240] {
        assert_eq!(
            g.tuned(d as u64, scrolling_pair(pair(406, 1000 + d)), &c),
            (d != 150).then_some(Scroll(0, 1))
        );
    }
}
#[test]
fn r12_scroll_all_angles() {
    for (dx, dy) in [
        (1, 0),
        (0, 1),
        (1, 1),
        (-1, 1),
        (-1, -1),
        (1, -1),
        (0, -1),
        (-1, 0),
    ] {
        for ratio in 1..=6 {
            let mut g = Gestures::default();
            let c = zoom_cfg();
            g.tuned(0, pair(400, 1000), &c);
            for d in [20, 40, 60, 80] {
                let frame = f(&[
                    (400 + dx * d, 900 + dy * d),
                    (1000 + dx * d * ratio, 900 + dy * d * ratio),
                ]);
                assert_eq!(
                    g.tuned(d as u64, scrolling_pair(frame), &c),
                    matches!(d, 20 | 60).then_some(Scroll(0, 1))
                );
            }
        }
    }
}

#[test]
fn r13_horizontal_after_vertical_noise() {
    for sign in [-1, 1] {
        let mut g = Gestures::default();
        let c = zoom_cfg();
        g.tuned(0, two(900, 800), &c);
        assert_eq!(
            g.tuned(10, scroll(two(900 + 14 * sign, 803), sign, 3), &c),
            None
        );
        assert_eq!(
            g.tuned(20, scroll(two(900 + 40 * sign, 804), 25 * sign, 1), &c),
            Some(Scroll(sign as i16, 0))
        );
    }
}
#[test]
fn r13_near_edge_pan_is_not_notification() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    g.tuned(0, two(178, 800), &c);
    assert_eq!(
        g.tuned(60, scroll(two(518, 800), 52, 0), &c),
        Some(Scroll(2, 0))
    );
    assert_eq!(g.tuned(80, up(), &c), None);
}
#[test]
fn r20_slow_edge_start_can_finish_as_swipe() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    g.tuned(0, two(48, 800), &c);
    assert_eq!(g.tuned(110, scroll(two(128, 800), 32, 0), &c), None);
    assert_eq!(g.tuned(220, scroll(two(408, 800), 32, 0), &c), None);
    assert_eq!(g.edge_trace().unwrap().early, "slow");
    assert_eq!(g.tuned(260, up(), &c), Some(Click(Edge)));
}
#[test]
fn vertical_uses_separate_start_and_repeat_distances() {
    for (dt, expected) in [(32, &[1, 4, 7][..]), (10, &[1, 3, 5, 6, 8][..])] {
        let mut g = Gestures::default();
        let c = zoom_cfg();
        g.tuned(0, two(900, 800), &c);
        for j in 1..=8 {
            assert_eq!(
                g.tuned(j * dt, scroll(two(900, 800 + j as i32 * 32), 2, 32), &c),
                expected.contains(&j).then_some(Scroll(0, 1))
            );
        }
    }
}
#[test]
fn r13_horizontal_gain_and_fraction() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    g.tuned(0, two(900, 800), &c);
    for j in 1..=4 {
        assert_eq!(
            g.tuned(j * 10, scroll(two(900 + j as i32 * 32, 800), 32, 0), &c),
            Some(Scroll(if j == 4 { 2 } else { 1 }, 0))
        );
    }
}

fn right_cfg() -> [u8; 16] {
    [245, 3, 50, 50, 50, 100, 2, 0, 16, 250, 0, 12, 60, 0, 50, 1]
}
#[test]
fn right_tap_jitter_and_staggered_lift() {
    let mut g = Gestures::default();
    let c = right_cfg();
    g.tuned(0, one(400), &c);
    for i in 1..=10 {
        let d = (i as i32 % 2) * 7;
        assert_eq!(
            g.tuned(i * 10, f(&[(400 + d, 800), (900 - d, 820)]), &c),
            None
        );
    }
    g.tuned(115, one(402), &c);
    assert_eq!(g.tuned(130, up(), &c), Some(Click(Right)));
    assert_eq!(g.tuned(131, up(), &c), None);
}
#[test]
fn right_tap_ignores_empty_scroll_flag() {
    let mut g = Gestures::default();
    let mut c = right_cfg();
    c[1] = 0;
    g.tuned(0, two(300, 800), &c);
    g.tuned(20, scroll(two(301, 800), 0, 0), &c);
    assert_eq!(g.tuned(80, lift(false), &c), Some(Click(Right)));
}
#[test]
fn right_tap_rejects_motion_hold_and_retouch() {
    for (mid, t) in [(two(390, 800), 90), (two(300, 800), 270), (one(300), 95)] {
        let mut g = Gestures::default();
        let c = right_cfg();
        g.tuned(0, two(300, 800), &c);
        g.tuned(25, mid, &c);
        g.tuned(50, two(300, 800), &c);
        assert_eq!(g.tuned(t, lift(false), &c), None);
    }
}
#[test]
fn right_tap_never_follows_real_scroll() {
    let mut g = Gestures::default();
    let c = right_cfg();
    g.tuned(0, two(300, 800), &c);
    assert!(matches!(
        g.tuned(25, scroll(two(300, 830), 0, 64), &c),
        Some(Scroll(..))
    ));
    assert_eq!(g.tuned(80, lift(false), &c), None);
}

fn light_cfg() -> [u8; 16] {
    let mut c = right_cfg();
    c[0] = 241;
    c
}
#[test]
fn light_pair_replay_logged_radii_with_one_unstable_contact() {
    for (ms, r2, chip) in [
        (187, 8269, false),
        (105, 13549, false),
        (183, 3625, false),
        (154, 4905, true),
    ] {
        let mut g = Gestures::default();
        let c = light_cfg();
        let (x, y) = (0..121)
            .find_map(|x| (0..121).find(|y| x * x + y * y == r2).map(|y| (x, y)))
            .unwrap();
        g.tuned(0, pair(400, 1000), &c);
        g.tuned(25, pair(401, 1001), &c);
        g.tuned(ms - 15, f(&[(400 + x, 900 + y), (1002, 900)]), &c);
        assert_eq!(
            g.tuned(ms, if chip { lift(false) } else { up() }, &c),
            Some(Click(Right))
        );
        assert_eq!(g.tuned(ms + 1, up(), &c), None);
    }
}
#[test]
fn light_pair_native_confirmation_overrides_single_contact_on_lift() {
    let c = light_cfg();
    for (lift_frame, want) in [(lift(false), Right), (lift(true), Left)] {
        let mut g = Gestures::default();
        g.tuned(0, one(500), &c);
        assert_eq!(g.tuned(110, lift_frame, &c), Some(Click(want)));
    }
    let mut g = Gestures::default();
    g.tuned(0, one(500), &c);
    g.tuned(
        50,
        Frame {
            relative: Point(15, 0),
            ..one(515)
        },
        &c,
    );
    assert_eq!(g.tuned(100, lift(false), &c), None);
}
#[test]
fn light_pair_rejects_sustained_motion_and_coordinated_motion() {
    let c = light_cfg();
    for (a, b) in [(480, 1000), (480, 1080), (300, 1100)] {
        let mut g = Gestures::default();
        g.tuned(0, pair(400, 1000), &c);
        for t in [25, 40, 55, 70] {
            g.tuned(t, pair(a, b), &c);
        }
        assert_eq!(g.tuned(120, up(), &c), None);
    }
}
#[test]
fn light_pair_brief_extra_contact_does_not_trigger_overview() {
    let c = light_cfg();
    let mut g = Gestures::default();
    g.tuned(0, f(&[(600, 600), (1000, 600)]), &c);
    g.tuned(40, three(800, 800, 200), &c);
    g.tuned(51, three(800, 783, 200), &c);
    g.tuned(70, f(&[(600, 600), (1000, 600)]), &c);
    assert_eq!(g.tuned(120, up(), &c), Some(Click(Right)));
}
#[test]
fn light_pair_stable_third_can_still_swipe() {
    let c = light_cfg();
    let mut g = Gestures::default();
    g.tuned(0, f(&[(600, 600), (1000, 600)]), &c);
    for t in [10, 20, 40, 60] {
        g.tuned(t, three(800, 800, 200), &c);
    }
    g.tuned(90, three(800, 710, 200), &c);
    assert_eq!(g.tuned(120, up(), &c), Some(Click(Up)));
}

#[test]
fn r15_scroll_across_ranges_and_short_strokes() {
    for (x, y) in [(250, 200), (820, 200), (260, 820), (696, 250)] {
        for (dx, dy) in [(1i16, 0i16), (-1, 0), (0, 1), (0, -1)] {
            for zoom in [0, 2] {
                let mut c = light_cfg();
                c[1] = zoom;
                let mut s = Sensor::detect([0, 40, 0, 15], [4, 0, 3, 0]).unwrap();
                let mut g = Gestures::default();
                let mut ticks = (0, 0);
                for i in 0..=12 {
                    let a = (x + i * dx) as u16;
                    let b = (y + i * dy) as u16;
                    let mut p = packet(&[(a, b), (a + 70, b + 60)]);
                    if i > 0 {
                        p[2] = 2;
                        p[6..8].copy_from_slice(&dx.to_be_bytes());
                        p[8..10].copy_from_slice(&dy.to_be_bytes());
                    }
                    let frame = s.decode(&p);
                    assert!(!frame.invalid, "{a}/{b}");
                    match g.tuned(i as u64 * 10, frame, &c) {
                        Some(Scroll(h, v)) => {
                            ticks.0 += h;
                            ticks.1 += v;
                        }
                        None => {}
                        o => panic!("{o:?}"),
                    }
                }
                assert_eq!(ticks, (dx, dy), "{x}/{y} zoom={zoom}");
                assert_eq!(g.tuned(140, s.decode(&packet(&[])), &c), None);
            }
        }
    }
}
#[test]
fn r15_bounds_apply_to_whole_packet() {
    let mut s = Sensor::detect([0, 40, 0, 15], [4, 0, 3, 0]).unwrap();
    for coords in [
        &[(901, 110), (100, 905)][..],
        &[(1025, 10), (12, 12)],
        &[(30, 50), (800, 801)],
    ] {
        assert!(s.decode(&packet(coords)).invalid);
    }
    let mut palm = packet(&[(900, 500), (800, 600)]);
    palm[4] = 2;
    assert!(s.decode(&palm).invalid);
    assert!(
        !s.decode(&packet(&[(900, 500), (800, 600), (700, 400)]))
            .invalid
    );
}
#[test]
fn r15_pending_scroll_does_not_leak_into_pinch_or_next_touch() {
    let mut g = Gestures::default();
    let c = light_cfg();
    g.tuned(0, pair(400, 1000), &c);
    assert_eq!(g.tuned(10, scroll(pair(401, 1001), 0, 13), &c), None);
    assert_eq!(g.tuned(15, scroll(pair(378, 1022), 0, 20), &c), None);
    assert_eq!(g.tuned(20, scroll(pair(360, 1040), 0, 20), &c), None);
    assert_eq!(
        g.tuned(30, scroll(pair(310, 1090), 0, 20), &c),
        Some(Shortcut(11))
    );
    assert_eq!(g.tuned(40, up(), &c), None);
    g.tuned(50, pair(400, 1000), &c);
    // 15 is below the new first tick threshold of 18. A leaked 13 would trip it.
    assert_eq!(g.tuned(60, scroll(pair(420, 1020), 0, 15), &c), None);
    assert_eq!(g.tuned(70, scroll(pair(430, 1030), 0, 10), &c), Some(Scroll(0, 1)));
}

#[test]
fn r15_scale_is_constant_until_lift() {
    let mut sensor = Sensor::detect([0, 40, 0, 15], [4, 0, 3, 0]).unwrap();
    for x in [760, 766, 772, 778, 784] {
        let frame = sensor.decode(&packet(&[(x, 300), (500, 400)]));
        assert!(!frame.invalid);
        assert_eq!(frame.slots[0], Some(Point(i32::from(x) * WIDTH / 768, 900)));
    }
    sensor.decode(&packet(&[]));
    let frame = sensor.decode(&packet(&[(784, 300), (500, 400)]));
    assert!(sensor.alternate_axes());
    assert_eq!(frame.slots[0], Some(Point(1568, 1200)));
}

#[test]
fn r15_scroll_fraction_survives_missing_chip_flag() {
    let mut g = Gestures::default();
    let mut c = light_cfg();
    c[1] = 0;
    g.tuned(0, two(500, 400), &c);
    assert_eq!(g.tuned(10, scroll(two(500, 416), 0, 16), &c), None);
    assert_eq!(g.tuned(20, two(500, 416), &c), None);
    assert_eq!(
        g.tuned(30, scroll(two(500, 432), 0, 16), &c),
        Some(Scroll(0, 1))
    );
}

#[test]
fn r16_uneven_scroll_beats_small_reverse_drift() {
    for sign in [-1, 1] {
        let c = light_cfg();
        let mut g = Gestures::default();
        g.tuned(0, pair(500, 1200), &c);
        let mut ticks = 0;
        for i in 1..=5 {
            let pts = pair(500 - sign * 10 * i, 1200 + sign * 55 * i);
            match g.tuned(i as u64 * 10, scroll(pts, 32 * sign, 0), &c) {
                Some(Scroll(x, 0)) => ticks += x.abs(),
                None => {}
                other => panic!("unexpected {other:?}"),
            }
        }
        assert!(ticks > 0);
        assert_eq!(g.tuned(80, up(), &c), None);
    }
}
#[test]
fn r16_planted_finger_then_scroll() {
    let c = light_cfg();
    let mut g = Gestures::default();
    g.tuned(0, pair(400, 1000), &c);
    for i in 1..=4 {
        assert_eq!(g.tuned(i as u64 * 10, pair(400, 1000 + 55 * i), &c), None);
    }
    assert!(matches!(
        g.tuned(60, scroll(pair(420, 1250), 35, 0), &c),
        Some(Scroll(_, 0))
    ));
}
#[test]
fn r16_single_spike_then_parallel_travel() {
    let c = light_cfg();
    let mut g = Gestures::default();
    g.tuned(0, pair(400, 1000), &c);
    assert_eq!(g.tuned(10, pair(300, 1100), &c), None);
    for i in 1..=4 {
        assert!(matches!(
            g.tuned(
                (i + 1) as u64 * 10,
                scroll(pair(300 + i * 10, 1100 + i * 10), 32, 0),
                &c
            ),
            Some(Scroll(_, 0))
        ));
    }
}
#[test]
fn r16_static_span_jump_is_not_zoom() {
    let c = light_cfg();
    let mut g = Gestures::default();
    g.tuned(0, pair(400, 1000), &c);
    for i in 1..=8 {
        assert_eq!(g.tuned(i * 10, pair(300, 1100), &c), None);
    }
}

#[test]
fn r16_clear_diagonal_pinch_and_spread() {
    for sign in [-1, 1] {
        let mut g = Gestures::default();
        let c = light_cfg();
        for i in 0..=3 {
            let d = sign * i * 22;
            let frame = f(&[(500 - d, 600 - d), (1000 + d, 1100 + d)]);
            let want = (i == 3).then_some(Shortcut(if sign > 0 { 11 } else { 12 }));
            assert_eq!(g.tuned(i as u64 * 10, frame, &c), want);
        }
        assert_eq!(g.tuned(60, up(), &c), None);
    }
}
#[test]
fn r16_scroll_lock_survives_opposing_drift() {
    let mut g = Gestures::default();
    let c = light_cfg();
    g.tuned(0, pair(400, 1000), &c);
    assert_eq!(
        g.tuned(10, scroll(pair(410, 1010), 32, 0), &c),
        Some(Scroll(1, 0))
    );
    for i in 1..=4 {
        assert!(matches!(
            g.tuned(
                (1 + i) as u64 * 10,
                scroll(pair(410 - i * 40, 1010 + i * 40), 32, 0),
                &c
            ),
            Some(Scroll(_, 0))
        ));
    }
    assert_eq!(g.tuned(70, up(), &c), None);
}

fn swipe17(path: &[(i32, i32)], threshold: u8) -> Option<Output> {
    let mut c = light_cfg();
    c[8] = threshold;
    let mut g = Gestures::default();
    g.tuned(0, three(900, 1000, 200), &c);
    for (i, &(x, y)) in path.iter().enumerate() {
        assert_eq!(
            g.tuned((i + 1) as u64 * 12, three(900 + x, 1000 + y, 200), &c),
            None
        );
    }
    let end = (path.len() + 1) as u64 * 12;
    let action = g.tuned(end, up(), &c);
    assert_eq!(g.tuned(end + 10, up(), &c), None);
    action
}
#[test]
fn r17_horizontal_after_vertical_landing() {
    for x in [-1, 1] {
        for y in [-1, 1] {
            for d in [16, 40, 80] {
                let path = [
                    (x * 5, y * d),
                    (x * 25, y * (d + 4)),
                    (x * 95, y * (d + 9)),
                    (x * 210, y * (d + 15)),
                ];
                assert_eq!(
                    swipe17(&path, d as u8),
                    Some(Click(if x < 0 { SwipeLeft } else { SwipeRight }))
                );
            }
        }
    }
}
#[test]
fn r17_vertical_after_horizontal_landing() {
    for x in [-1, 1] {
        for y in [-1, 1] {
            assert_eq!(
                swipe17(&[(x * 20, y * 4), (x * 29, y * 19), (x * 48, y * 175)], 16),
                Some(Click(if y < 0 { Up } else { Down }))
            );
        }
    }
}
#[test]
fn r17_short_clean_swipes_and_release_noise() {
    for d in [16, 40, 100] {
        assert_eq!(swipe17(&[(d, 0)], d as u8), Some(Click(SwipeRight)));
        assert_eq!(swipe17(&[(0, -d)], d as u8), Some(Click(Up)));
        assert_eq!(
            swipe17(&[(-2 * d, 0), (-5, d)], d as u8),
            Some(Click(SwipeLeft))
        );
    }
}
#[test]
fn r17_ambiguous_diagonal_does_not_open_overview() {
    assert_eq!(swipe17(&[(2, -18), (45, -50), (90, -103)], 16), None);
    assert_eq!(swipe17(&[(3, 18), (52, 54), (110, 110)], 16), None);
}

fn landing_pair(x: i32) -> Frame {
    let mut pair = three(x, 1000, 200);
    pair.slots[2] = None;
    pair
}

#[test]
fn r18_staggered_swipes_match_simultaneous_in_both_directions() {
    let c = light_cfg();
    for sign in [-1, 1] {
        for stagger in [false, true] {
            let mut g = Gestures::default();
            let start = if stagger {
                landing_pair(900)
            } else {
                three(900, 1000, 200)
            };
            assert_eq!(g.tuned(0, start, &c), None);
            for (t, dx) in [(10, 20), (20, 55), (60, 300)] {
                assert_eq!(g.tuned(t, three(900 + sign * dx, 1000, 200), &c), None);
            }
            assert_eq!(
                g.tuned(120, up(), &c),
                Some(Click(if sign < 0 { SwipeLeft } else { SwipeRight }))
            );
        }
    }
}

#[test]
fn r18_fractional_scroll_can_promote_only_on_early_arrival() {
    let c = light_cfg();
    for arrival in [20, 50, 51, 53, 70, 71, 80] {
        let mut g = Gestures::default();
        g.tuned(0, landing_pair(900), &c);
        assert_eq!(g.tuned(10, scroll(landing_pair(920), 12, 0), &c), None);
        assert!(g.scroll_motion);
        for (t, x) in [(arrival, 930), (arrival + 12, 1010), (arrival + 24, 1010)] {
            assert_eq!(g.tuned(t, three(x, 1000, 200), &c), None);
        }
        assert_eq!(
            g.tuned(150, up(), &c),
            (arrival <= 70).then_some(Click(SwipeRight))
        );
    }
}

#[test]
fn r18_real_tick_prevents_promotion_even_inside_landing_window() {
    let c = light_cfg();
    let mut g = Gestures::default();
    g.tuned(0, landing_pair(900), &c);
    assert!(matches!(
        g.tuned(10, scroll(landing_pair(964), 64, 0), &c),
        Some(Scroll(..))
    ));
    for (t, x) in [(20, 970), (50, 1090), (80, 1200)] {
        assert_eq!(g.tuned(t, three(x, 1000, 200), &c), None);
    }
    assert_eq!(g.tuned(110, up(), &c), None);
}

#[test]
fn r18_no_wheel_during_third_confirmation() {
    let c = light_cfg();
    let mut g = Gestures::default();
    g.tuned(0, landing_pair(900), &c);
    for (t, x) in [(10, 970), (22, 1090), (34, 1090)] {
        assert_eq!(g.tuned(t, scroll(three(x, 1000, 200), 70, 0), &c), None);
    }
    assert_eq!(g.tuned(100, up(), &c), Some(Click(SwipeRight)));
}

#[test]
fn edge19_spaced_contacts_swipe_once_without_scroll() {
    for c in [CFG, zoom_cfg()] {
        for (x, far) in [(50, 610), (120, 970), (160, 1100)] {
            for duration in [110, 260] {
                let mut g = Gestures::default();
                g.tuned(0, one(x), &c);
                for step in 0..=10 {
                    let dx = step * 36;
                    let frame = f(&[(x + dx, 800 + step * 4), (far + dx, 1080 + step * 3)]);
                    assert_eq!(
                        g.tuned(20 + step as u64 * duration / 10, scroll(frame, 30, 1), &c),
                        None
                    );
                }
                assert_eq!(g.tuned(40 + duration, one(x + 360), &c), None);
                assert_eq!(g.tuned(50 + duration, up(), &c), Some(Click(Edge)));
                assert_eq!(g.tuned(70 + duration, up(), &c), None);
            }
        }
    }
}
#[test]
fn edge19_center_right_vertical_and_pinch_do_not_trigger() {
    for (x, far, dx, dx2, dy) in [
        (320, 1050, 400, 400, 0),
        (1200, 1950, -400, -400, 0),
        (40, 800, 50, 50, 460),
        (40, 800, 0, 500, 0),
        (40, 800, 520, 0, 0),
        (40, 800, 360, 360, 350),
    ] {
        let mut g = Gestures::default();
        let c = zoom_cfg();
        for step in 0..=10 {
            let frame = f(&[
                (x + dx * step / 10, 700 + dy * step / 10),
                (far + dx2 * step / 10, 850 + dy * step / 10),
            ]);
            g.tuned(15 * step as u64, frame, &c);
        }
        assert_ne!(g.tuned(180, up(), &c), Some(Click(Edge)));
    }
}

#[test]
fn r20_stagger_and_vertical_start_can_recover() {
    // First sample matches a rejection in R19. Later positions are synthetic.
    for (t, x1, x2, d1, d2, y) in [
        (55, 18, 32, 246, 16, 24),
        (37, 18, 24, 0, 0, 102),
        (113, 18, 24, 35, 32, 9),
        (149, 20, 24, 250, 12, 30),
    ] {
        for c in [CFG, zoom_cfg()] {
            let mut g = Gestures::default();
            let frame = |u, v, dy| f(&[(x1 + u, 780 + dy), (x2 + v, 1640 + dy)]);
            g.tuned(0, frame(0, 0, 0), &c);
            assert_eq!(g.tuned(t, scroll(frame(d1, d2, y), 30, 0), &c), None);
            assert_eq!(g.tuned(165, scroll(frame(360, 195, 85), 40, 0), &c), None);
            assert_eq!(g.tuned(210, scroll(frame(474, 344, 75), 50, 0), &c), None);
            assert_eq!(g.tuned(255, up(), &c), Some(Click(Edge)));
            assert_eq!(g.tuned(265, up(), &c), None);
        }
    }
}
#[test]
fn r20_deadline_and_no_late_takeover() {
    for ms in [450, 550, 551] {
        let mut g = Gestures::default();
        g.update(0, two(48, 700));
        assert_eq!(g.update(170, scroll(two(96, 700), 8, 0)), None);
        let out = g.update(ms, scroll(two(440, 700), 64, 0));
        assert_eq!(out.is_some(), ms > 550);
        assert_eq!(g.update(ms + 20, up()), (ms <= 550).then_some(Click(Edge)));
    }
}
#[test]
fn r20_edge_yields_to_vertical_scroll_and_spread() {
    let mut g = Gestures::default();
    let c = zoom_cfg();
    g.tuned(0, two(48, 700), &c);
    assert!(matches!(
        g.tuned(70, scroll(two(52, 920), 0, 64), &c),
        Some(Scroll(0, _))
    ));
    g.tuned(180, two(448, 920), &c);
    assert_eq!(g.tuned(250, up(), &c), None);
    let mut g = Gestures::default();
    g.tuned(0, pair(110, 700), &c);
    let mut zoom = false;
    for d in [30, 50, 70, 90] {
        let out = g.tuned(d as u64, pair(110 - d, 700 + d), &c);
        zoom |= matches!(out, Some(Shortcut(11)));
    }
    assert!(zoom);
    assert_eq!(g.tuned(200, up(), &c), None);
}

#[test]
fn r21_hold_timer_once_even_without_new_frames() {
    for (frame, want) in [(two(500, 800), Click(Lookup)), (three(800, 800, 200), Click(ThreeHold))] {
        let mut g = Gestures::default();
        assert_eq!(g.update(20, frame), None);
        assert_eq!(g.hold_deadline(), Some(470));
        assert_eq!(g.poll_hold(469), None);
        assert_eq!(g.poll_hold(470), Some(want));
        assert_eq!(g.poll_hold(920), None);
        assert_eq!(g.update(930, frame), None);
        assert_eq!(g.update(960, one(500)), None);
        assert_eq!(g.update(990, lift(false)), None);
        assert_eq!(g.update(1100, three(800, 800, 200)), None);
        assert_eq!(g.update(1170, up()), None);
    }
}

#[test]
fn r21_contact_count_changes_restart_deadline_and_jitter_is_bounded() {
    let mut g = Gestures::default();
    let mut start = three(800, 800, 200);
    start.slots[2] = None;
    g.update(0, start);
    g.update(20, three(800, 800, 200));
    assert_eq!(g.poll_hold(41), None);
    for i in 0..45 {
        assert_eq!(
            g.update(50 + i * 10, three(800 + (i % 2) as i32 * 6, 800, 200)),
            None
        );
    }
    assert_eq!(g.update(500, three(800, 800, 200)), Some(Click(ThreeHold)));
    assert_eq!(g.update(600, up()), None);
}

#[test]
fn r21_no_hold_after_scroll_swipe_spread_pinch_or_cancel() {
    for span in [120, 300] {
        let mut g = Gestures::default();
        g.update(0, three(800, 800, 200));
        g.update(40, three(800, 800, span));
        g.update(80, three(800, 800, span));
        assert_eq!(g.poll_hold(500), None);
        assert_eq!(g.update(510, up()), None);
    }
    let mut g = Gestures::default();
    g.update(0, two(500, 700));
    g.update(30, scroll(two(510, 700), 32, 0));
    assert_eq!(g.poll_hold(500), None);
    assert_eq!(g.update(510, up()), None);
    g.update(620, three(800, 800, 200));
    g.update(650, three(760, 800, 200));
    assert_eq!(g.poll_hold(1100), None);
    assert_eq!(g.update(1150, up()), Some(Click(SwipeLeft)));
    g.update(1200, two(500, 700));
    g.cancel();
    assert_eq!(g.poll_hold(1800), None);
}
#[test]
fn r21_quick_tap_and_long_hold_never_overlap() {
    for (ms, want) in [
        (250, None),
        (251, None),
        (449, None),
        (450, Some(Click(ThreeHold))),
    ] {
        let mut g = Gestures::default();
        g.tuned(0, three(800, 800, 200), &CFG);
        assert_eq!(g.tuned(ms, up(), &CFG), want);
    }
}

#[test]
fn r22_staggered_landing_ignores_tap_drift_but_keeps_swipes() {
    let c = [247, 3, 50, 50, 50, 100, 2, 0, 16, 250, 0, 12, 44, 1, 80, 1];
    for (x, y, want) in [
        (-4, -22, None), (-4, -5, None), (0, 0, None),
        (0, -45, Some(Click(Up))), (-64, 0, Some(Click(SwipeLeft))), (0, 100, Some(Click(Down))),
    ] {
        let mut g = Gestures::default();
        g.tuned(0, landing_pair(900), &c);
        g.tuned(4, three(900, 1000, 200), &c);
        g.tuned(28, three(900, 1000, 200), &c);
        g.tuned(152, three(900 + x, 1000 + y, 200), &c);
        g.tuned(180, landing_pair(900), &c);
        assert_eq!(g.tuned(201, up(), &c), want);
        assert_eq!(g.poll_hold(600), None);
    }
}
#[test]
fn r22_small_drift_still_fires_one_hold() {
    let mut c = CFG;
    c[8] = 16;
    let mut g = Gestures::default();
    g.tuned(0, three(900, 1000, 200), &c);
    assert_eq!(g.tuned(175, three(896, 978, 200), &c), None);
    assert_eq!(g.poll_hold(450), Some(Click(ThreeHold)));
    assert_eq!(g.poll_hold(920), None);
    assert_eq!(g.tuned(921, up(), &c), None);
}

const R23_CONFIG: [u8; 16] = [247, 3, 50, 50, 50, 100, 2, 0, 16, 250, 0, 12, 44, 1, 80, 1];

// R22 logged peaks, not raw trajectories. Model a 150ms landing then no IRQ.
#[test]
fn r23_drift_then_settle_on_quiet_bus() {
    for (x, y) in [(-5,-34), (-7,-40), (-6,-56), (-2,-81), (0,-100)] {
        let mut g = Gestures::default();
        for i in 0..=10 {
            let frame = three(900+x*i/10, 1500+y*i/10, 200);
            assert_eq!(g.tuned(i as u64 * 15, frame, &R23_CONFIG), None);
        }
        assert_eq!(g.hold_deadline(), Some(450));
        assert_eq!(g.poll_hold(449), None);
        assert_eq!(g.poll_hold(450), Some(Click(ThreeHold)));
        assert_eq!(g.tuned(650, three(900, 500, 200), &R23_CONFIG), None);
        assert_eq!(g.tuned(900, up(), &R23_CONFIG), None);
    }
}

#[test]
fn r23_continuous_motion_and_intentional_swipes_win() {
    for (x,y,ms,want) in [(54,-1104,150,Up),(0,-70,450,Up),(0,85,450,Down),
        (90,0,450,SwipeRight),(-60,0,450,SwipeLeft),(0,-101,200,Up),
        (0,-64,40,Up),(40,0,30,SwipeRight)] {
        let mut g=Gestures::default();
        for i in 0..=15 {
            let frame=three(900+x*i/15,1500+y*i/15,200);
            assert_eq!(g.tuned((ms*i/15) as u64,frame,&R23_CONFIG),None);
        }
        assert_eq!(g.poll_hold(650),None);
        assert_eq!(g.tuned(800,up(),&R23_CONFIG),Some(Click(want)));
        assert_eq!(g.tuned(900,up(),&R23_CONFIG),None);
    }
}

#[test]
fn r23_staggered_arrival_jitter_and_release_at_deadline() {
    let mut g=Gestures::default();
    g.tuned(0,landing_pair(900),&R23_CONFIG);
    g.tuned(15,three(900,1000,200),&R23_CONFIG);
    g.tuned(40,three(900,997,200),&R23_CONFIG);
    g.tuned(160,three(900,930,200),&R23_CONFIG);
    for i in 0..30 {
        assert_eq!(g.tuned(180+i*10,three(900,930+(i%2) as i32*3,200),&R23_CONFIG),None);
    }
    assert_eq!(g.tuned(490,up(),&R23_CONFIG),Some(Click(ThreeHold)));
    assert_eq!(g.poll_hold(550),None);
}

#[test]
fn r23_reject_retouch_and_pair_drift() {
    let mut g=Gestures::default();
    g.tuned(0,three(900,1000,200),&R23_CONFIG);
    g.tuned(200,landing_pair(900),&R23_CONFIG);
    g.tuned(210,three(900,1000,200),&R23_CONFIG);
    assert_eq!(g.poll_hold(460),None);
    assert_eq!(g.tuned(500,up(),&R23_CONFIG),None);
    g.tuned(600,two(800,800),&R23_CONFIG);
    g.tuned(780,two(860,800),&R23_CONFIG);
    assert_eq!(g.poll_hold(1100),None);
}

#[test]
fn r24_staggered_up_after_pair_motion() {
    extern crate std;
    for arrival in [50, 51, 53, 70, 71, 80] {
        let mut g = Gestures::default();
        let c = &R23_CONFIG;
        assert_eq!(g.tuned(0, landing_pair(900), c), None);
        // Moving together at touchdown can look like a scroll before confirmation.
        let first = scroll(three(900, 980, 200), 0, -12);
        assert_eq!(g.tuned(arrival, first, c), None);
        let pair = g.pair_status();
        for dt in [12, 24, 48] {
            assert_eq!(g.tuned(arrival + dt, three(900, 980 - dt as i32 * 4, 200), c), None);
        }
        let result = g.tuned(180, up(), c);
        std::println!("arrival={arrival} pair={pair:?} release={result:?}");
        assert_eq!(result, (arrival <= 70).then_some(Click(Up)));
        assert_eq!(g.tuned(200, up(), c), None);
    }
}

#[test]
fn r24_scroll_tick_blocks_late_third_finger() {
    for arrival in [51, 53, 70] {
        let mut g = Gestures::default();
        let c = &R23_CONFIG;
        g.tuned(0, landing_pair(900), c);
        let pair = f(&[(700, 736), (1100, 736)]);
        assert!(matches!(g.tuned(30, scroll(pair, 0, -64), c), Some(Scroll(..))));
        for dt in [0, 12, 24, 48] {
            assert_eq!(g.tuned(arrival + dt, three(900, 936 - dt as i32 * 4, 200), c), None);
        }
        assert_eq!(g.tuned(180, up(), c), None);
    }
}

#[test]
fn r25_trace_distinguishes_intent_from_actual_wheel() {
    for (motion, reason) in [(12, "scroll_intent"), (64, "wheel")] {
        let mut g = Gestures::default();
        g.tuned(0, landing_pair(900), &R23_CONFIG);
        g.tuned(15, scroll(landing_pair(920), motion, 0), &R23_CONFIG);
        g.tuned(74, three(940, 950, 200), &R23_CONFIG);
        assert_eq!(g.diagnostic().0, reason);
        assert_eq!(g.tuned(160, up(), &R23_CONFIG), None);
        assert_eq!(g.diagnostic().0, "");
    }
}

#[test]
fn r25_trace_rejection_and_stillness() {
    let mut g = Gestures::default();
    g.tuned(0, three(900, 950, 200), &R23_CONFIG);
    assert_eq!(g.diagnostic().2, "no_motion");
    g.tuned(200, three(900, 950, 270), &R23_CONFIG);
    assert_eq!(g.diagnostic().1, "spacing");
    assert_eq!(g.tuned(700, up(), &R23_CONFIG), None);
    g.tuned(800, three(900, 950, 200), &R23_CONFIG);
    g.tuned(1200, three(900, 900, 200), &R23_CONFIG);
    assert_eq!(g.poll_hold(1250), None);
    assert_eq!(g.diagnostic().1, "moving_at_deadline");
    assert_eq!(g.tuned(1800, up(), &R23_CONFIG), Some(Click(Up)));
}

#[test]
fn r25_trace_distinguishes_replacement_and_incoherent_motion() {
    let mut g = Gestures::default();
    let mut frame = three(900, 950, 200);
    g.tuned(0, frame, &R23_CONFIG);
    frame.slots[0] = Some(Point(720, 750));
    g.tuned(15, frame, &R23_CONFIG);
    assert_eq!(g.diagnostic().2, "incoherent");
    frame.slots.swap(0, 3);
    g.tuned(30, frame, &R23_CONFIG);
    assert_eq!(g.diagnostic().2, "slot_change");
    assert_eq!(g.tuned(90, up(), &R23_CONFIG), None);
}

const R27_LIVE: [u8; 16] = [247, 3, 36, 50, 50, 100, 2, 0, 16, 250, 0, 12, 44, 1, 80, 1];

#[test]
fn short_vertical_stroke_without_chip_flag_is_one_tick_not_a_click() {
    for sign in [-1, 1] {
        for natural in [true, false] {
            for zoom in [true, false] {
                let mut c = R27_LIVE;
                if !natural {
                    c[0] &= !64;
                }
                if !zoom {
                    c[1] &= !2;
                }
                let mut sensor = Sensor::detect([0, 58, 0, 15], [4, 0, 3, 0]).unwrap();
                // Alternate 1024 x 768 orientation seen on the actual R26.
                for i in 0..2 {
                    let x = if i == 0 { 820 } else { 340 };
                    let mut g = Gestures::default();
                    let mut ticks = 0;
                    for j in 0..=20 {
                        let y = (360 + sign * j) as u16;
                        let sample = sensor.decode(&packet(&[(x, y), (x + 110, y + 35)]));
                        assert!(!sample.invalid && !sample.scroll);
                        match g.tuned(j as u64 * 12, sample, &c) {
                            Some(Scroll(0, v)) => {
                                assert_eq!(v as i32, if natural { sign } else { -sign });
                                ticks += 1;
                            }
                            None => (),
                            other => panic!("{other:?}"),
                        }
                    }
                    assert_eq!(ticks, 1);
                    assert_eq!(g.tuned(249, sensor.decode(&packet(&[])), &c), None);
                }
            }
        }
    }
}

#[test]
fn delayed_native_report_does_not_replay_the_stroke() {
    let mut g = Gestures::default();
    let c = &R27_LIVE;
    assert_eq!(g.tuned(0, two(800, 800), c), None);
    assert_eq!(g.tuned(45, two(800, 830), c), None);
    assert_eq!(g.tuned(90, two(800, 864), c), Some(Scroll(0, 1)));
    // Late non-zero reports even though the contacts now stay put.
    for i in 1..=10 {
        assert_eq!(g.tuned(90 + i * 20, scroll(two(800, 864), 0, 320), c), None);
    }
    assert_eq!(g.tuned(320, scroll(two(800, 944), 0, 80), c), None);
    assert_eq!(g.tuned(380, two(800, 1024), c), Some(Scroll(0, 1)));
    assert_eq!(g.tuned(410, two(800, 864), c), Some(Scroll(0, -1)));
    assert_eq!(g.tuned(420, up(), c), None);
}

#[test]
fn no_position_scroll_on_noise_pinch_disabled_or_one_planted_finger() {
    for (ax, ay, bx, by, enabled) in [
        (0, 2, 0, 2, true),
        (0, 8, 0, -8, true),
        (0, 9, 0, 0, true),
        (10, 5, 10, 5, true),
        (0, 8, 0, 8, false),
    ] {
        let mut c = R27_LIVE;
        if !enabled {
            c[0] &= !32;
        }
        let mut g = Gestures::default();
        for i in 0..20 {
            let sample = f(&[(600 + i * ax, 700 + i * ay), (1100 + i * bx, 700 + i * by)]);
            assert_eq!(g.tuned(i as u64 * 12, sample, &c), None);
        }
    }
}

#[test]
fn native_bursts_are_bounded_and_speed_still_applies() {
    for (dt, speed, expected) in [
        (48, 25, 3), (48, 50, 5), (48, 100, 9),
        (30, 25, 3), (30, 50, 6), (30, 100, 9),
    ] {
        let mut g = Gestures::default();
        let mut c = R27_LIVE;
        c[3] = speed;
        g.tuned(0, two(800, 800), &c);
        let mut ticks = 0;
        for i in 1..=9 {
            let sample = scroll(two(800, 800 + i * 48), 0, if i == 1 { 900 } else { 48 });
            match g.tuned(i as u64 * dt, sample, &c) {
                Some(Scroll(0, 1)) => ticks += 1,
                None => (),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(ticks, expected);
    }
}

#[test]
fn coast_requires_fast_sustained_vertical_scroll() {
    let mut v = Coast::default();
    for (a, b, c, lift, want) in [
        (0, 0, 1, 10, None),
        (0, 1, 1, 10, None),
        (1, 1, -1, 10, None),
        (1, 1, 1, 55, None),
        (-1, -1, -1, 15, Some((0, -1, 1))),
    ] {
        for (ms, tick) in [(0, a), (30, b), (60, c)] {
            if tick != 0 {
                v.observe(ms, 0, tick);
            }
        }
        assert_eq!(v.release(60 + lift), want);
        assert_eq!(v.release(61 + lift), None);
    }
    for t in [0, 100, 200] {
        v.observe(t, 0, 1);
    }
    assert_eq!(v.release(201), None);
    v.observe(250, -1, 0);
    assert_eq!(v.release(280), Some((-1, 0, 3)));
}

#[test]
fn reversal_does_not_emit_a_throttled_tick_in_the_old_direction() {
    let mut g = Gestures::default();
    let c = &R27_LIVE;
    g.tuned(0, two(800, 800), c);
    assert_eq!(
        g.tuned(10, scroll(two(800, 830), 0, 30), c),
        Some(Scroll(0, 1))
    );
    assert_eq!(g.tuned(20, scroll(two(800, 980), 0, 150), c), None);
    assert_eq!(g.tuned(50, scroll(two(800, 950), 0, -30), c), None);
    assert_eq!(
        g.tuned(80, scroll(two(800, 880), 0, -70), c),
        Some(Scroll(0, -1))
    );
}

#[test]
fn equal_vertical_travel_accelerates_in_both_directions() {
    let mut c = R27_LIVE;
    c[3] = 65;
    for native in [true, false] {
        for direction in [-1, 1] {
            for natural in [true, false] {
                c[0] = (c[0] & !64) | if natural { 64 } else { 0 };
                let sign = if natural { direction } else { -direction };
                let mut previous = 0;
                for frames in [80, 40, 24, 20, 16, 12, 10] {
                    let mut g = Gestures::default();
                    let mut velocity = Coast::default();
                    let mut ticks = 0;
                    for i in 0..=frames {
                        let at = (i * 14) as u64;
                        let mut frame = two(800, 1200 + direction * i * (960 / frames));
                        if native && i > 0 {
                            frame = scroll(frame, 0, direction * (720 / frames));
                        }
                        let out = g.tuned(at, frame, &c);
                        velocity.brake(g.vertical_rate() * if natural { 1 } else { -1 });
                        match out {
                            Some(Scroll(0, y)) => {
                                assert_eq!(i32::from(y.signum()), sign);
                                assert!((1..=4).contains(&y.abs()));
                                if ticks == 0 { assert_eq!(y.abs(), 1); }
                                ticks += y.abs();
                                velocity.observe(at, 0, y);
                            }
                            None => (),
                            bad => panic!("{bad:?}"),
                        }
                    }
                    let lift = ((frames + 1) * 14) as u64;
                    assert_eq!(g.tuned(lift, up(), &c), None);
                    if let Some((x, y, n)) = velocity.release(lift) {
                        assert_eq!((x, i32::from(y)), (0, sign));
                        assert!(n <= 8);
                        ticks += i16::from(n);
                    }
                    assert!(ticks > previous, "{frames} frames: {ticks} vs {previous}");
                    previous = ticks;
                }
            }
        }
    }
}

#[test]
fn fast_position_start_never_replays_on_pause_or_reverse() {
    let mut g = Gestures::default();
    let c = &R27_LIVE;
    for i in 0..=6 {
        assert_eq!(g.tuned(i * 14, two(800, 600 + 80 * i as i32), c),
                   (i == 6).then_some(Scroll(0, 1)));
    }
    for i in 7..=12 {
        assert_eq!(g.tuned(i * 14, two(800, 1080), c), None);
    }
    assert_eq!(g.tuned(200, two(800, 1100), c), None);
    assert_eq!(g.tuned(240, two(800, 1080), c), None);
    assert_eq!(g.tuned(300, two(800, 920), c), Some(Scroll(0, -1)));
    assert_eq!(g.tuned(310, up(), c), None);
}

#[test]
fn no_acceleration_from_one_burst_or_a_stationary_finger() {
    for planted in [false, true] {
        let mut g = Gestures::default();
        let c = &R27_LIVE;
        for i in 0..=6 {
            let y = 800 + if planted { 80 * i } else if i == 3 { 320 } else { 0 };
            let b = if planted { 800 } else { y };
            let frame = f(&[(400, y), (900, b)]);
            let out = g.tuned(i as u64 * 14, scroll(frame, 0, 320), c);
            assert!(matches!(out, Some(Scroll(0, 1)) | None), "{out:?}");
        }
    }
}

#[test]
fn inertia_brakes_on_quiet_or_reverse_motion_before_a_new_tick() {
    for rate in [0, -300, 800, 6800] {
        let mut v = Coast::default();
        for i in 0..4 {
            v.brake(6800);
            v.observe(10 * i, 0, 3);
        }
        v.brake(rate);
        let count = v.release(40).map_or(0, |(_, _, n)| n);
        assert_eq!(count, match rate { 0 | -300 => 0, 800 => 1, _ => 8 });
    }
}

#[test]
fn glide_slows_and_cancels_even_on_the_due_scan() {
    for stop in 0..=8 {
        let mut g = Glide::new(0, 0, -1, 8);
        let mut now = 0;
        let mut last_gap = 0;
        for _ in 0..stop {
            let gap = g.wait_ms(now);
            assert!(gap > last_gap);
            now += gap;
            assert_eq!(g.poll(now - 1, false), None);
            assert_eq!(g.poll(now, false), Some(Scroll(0, -1)));
            last_gap = gap;
        }
        let due = now + g.wait_ms(now);
        assert_eq!(g.poll(due, true), None);
        assert_eq!(g.poll(due + 10, false), None);
        assert_eq!(g.remaining, 0);
    }
    let mut stalled = Glide::new(0, 0, 1, 8);
    assert_eq!(stalled.poll(100, false), None);
    assert_eq!(stalled.remaining, 0);
    let mut horizontal = Glide::new(0, -1, 0, 3);
    for t in [26, 58, 90] {
        assert_eq!(horizontal.poll(t, false), Some(Scroll(-1, 0)));
    }
    assert_eq!(horizontal.remaining, 0);
}

#[test]
fn r31_down_with_split_tail() {
    let mut g = Gestures::default();
    for i in 0..=12 {
        let mut frame = three(900, 700 + i * 65, 210);
        if i == 5 || i == 6 || i == 9 { frame.slots[0]=None; }
        assert_eq!(g.tuned(i as u64*10,frame,&R27_LIVE),None);
    }
    let verdict = g.diagnostic().2;
    assert_eq!(g.tuned(140,up(),&R27_LIVE),Some(Click(Down)),"{verdict}");
}

#[test]
fn r31_no_bridge_to_unrelated_finger_or_jump() {
    for moved in [0,1,2] {
        let mut g = Gestures::default();
        for i in 0..=7 {
            let mut frame = three(900, 700 + i * 65, 210);
            if i==5 || i==6 {frame.slots[0]=None;}
            if i==7 {frame.slots[moved]=Some(Point(1750,2800));}
            assert_eq!(g.tuned(i as u64*10,frame,&R27_LIVE),None);
        }
        assert_eq!(g.tuned(100,up(),&R27_LIVE),None);
    }
}

#[test]
fn r32_merge_requires_evidence_and_three_concordant_tracks() {
    let contact = |y| f(&[(350,y),(790,y),(1530,y)]);
    for (ms, broad, third, want) in [
        (180,1,1300,Some(Click(Down))),
        (180,0,1300,None), // no merge evidence
        (450,1,1300,None), // long interruption
        (180,1,800,None), // one stationary finger
        (180,1,300,None), // opposed motion
    ] {
        let mut g=Gestures::default();
        for t in [0,16,32,48] {assert_eq!(g.tuned(t,contact(800),&R27_LIVE),None);}
        let mut pair=f(&[(550,850),(1530,850)]);
        pair.broad=broad;
        for t in (64..ms).step_by(16) {
            pair.slots[1]=Some(Point(1530,850+((t-64) as i32*400/(ms-64) as i32)));
            assert_eq!(g.tuned(t,pair,&R27_LIVE),None);
        }
        let mut joined=contact(1300);
        joined.slots[0]=Some(Point(350,third));
        assert_eq!(g.tuned(ms,joined,&R27_LIVE),None);
        assert_eq!(g.tuned(ms+20,up(),&R27_LIVE),want);
        assert_eq!(g.tuned(ms+40,up(),&R27_LIVE),None);
    }
}

#[test]
fn r33_position_pan_when_native_missing_late_or_subtick() {
    for sign in [-1, 1] {
        for natural in [false, true] {
            for native in [None, Some(0), Some(2)] {
                let mut c = R27_LIVE;
                if !natural { c[0] &= !64; }
                let mut g = Gestures::default();
                let want = if natural { sign } else { -sign };
                for i in 0..=4 {
                    let mut p = two(900 + i * sign * 24, 800 + i * 3);
                    if let Some(step) = native {
                        p = scroll(p, step * sign, 0);
                    }
                    let out = g.tuned(i as u64 * 20, p, &c);
                    assert_eq!(out, (i == 4).then_some(Scroll(want as i16, 0)));
                }
                assert!(g.horizontal_from_positions());
                assert_eq!(g.tuned(100, scroll(two(900+96*sign,812), 600*sign, 100), &c), None);
                assert_eq!(g.tuned(120, two(900+128*sign,812), &c), Some(Scroll(want as i16,0)));
                assert_eq!(g.tuned(140, up(), &c), None);
                assert!(!g.horizontal_from_positions());
            }
        }
    }
}

#[test]
fn r33_native_pan_keeps_priority_and_speed() {
    let mut g = Gestures::default();
    for i in 0..=4 {
        let p = two(600 + 30*i, 850);
        let out = g.tuned(i as u64*20, if i==4 { scroll(p, 60, 0) } else { p }, &R27_LIVE);
        assert_eq!(out, (i==4).then_some(Scroll(2,0)));
    }
    assert!(!g.horizontal_from_positions());
    assert_eq!(g.tuned(120, two(900,850), &R27_LIVE),None);
}

#[test]
fn r33_no_pan_on_noise_pinch_anchored_contact_or_disabled() {
    for (a,b,enabled) in [(3,3,true),(-20,20,true),(18,0,true),(18,18,false)] {
        let mut c=R27_LIVE;
        if !enabled { c[0] &= !32; }
        let mut g=Gestures::default();
        for i in 0..12 {
            let p=f(&[(500+i*a,800),(1100+i*b,850)]);
            assert!(!matches!(g.tuned(i as u64*15,p,&c), Some(Scroll(..))));
        }
    }
}

#[test]
fn r33_pan_fallback_honors_rotation_and_lift() {
    let mut c=R27_LIVE;
    c[7]=1;
    let mut g=Gestures::default();
    for i in 0..=4 {
        let out=g.tuned(i as u64*20,two(900,1200+36*i),&c);
        assert_eq!(out,(i==4).then_some(Scroll(-1,0)));
    }
    assert_eq!(g.tuned(110,one(900),&c),None);
    assert!(!g.horizontal_from_positions());
    assert_eq!(g.tuned(120,up(),&c),None);
}

#[test]
fn r34_hold_allows_one_settling_contact_at_original_deadline() {
    for drift in [72, 90, 91] {
        let mut g = Gestures::default();
        g.tuned(0, pair(400, 1000), &zoom_cfg());
        g.tuned(120, f(&[(400, 900 + drift), (1000, 912)]), &zoom_cfg());
        assert_eq!(g.poll_hold(449), None);
        assert_eq!(g.poll_hold(450), (drift <= 90).then_some(Click(Lookup)));
        assert_eq!(g.poll_hold(700), None);
    }
}

#[test]
fn r34_staggered_curved_spread_requires_zoom_and_two_moving_fingers() {
    let path = [(137,113,76,211),(137,112,74,212),(144,93,63,217),
                (165,67,55,220),(183,56,49,222),(192,54,41,225)];
    for (enabled, anchored) in [(true,false),(false,false),(true,true)] {
        let mut c = zoom_cfg();
        if !enabled { c[1] = 0; }
        let mut g = Gestures::default();
        let mut zoom = 0;
        for (i, (x,y,u,v)) in path.into_iter().enumerate() {
            let b = if anchored { (76,211) } else { (u,v) };
            let frame = f(&[(x*2048/255,y*3072/255),(b.0*2048/255,b.1*3072/255)]);
            if let Some(o) = g.tuned(i as u64*45, frame, &c) {
                assert_eq!(o,Shortcut(11));
                zoom += 1;
            }
        }
        assert_eq!(zoom, u8::from(enabled && !anchored));
    }
}

#[test]
fn r37_split_factor_is_written_once_before_setup_complete() {
    let writes = SETTINGS.iter().filter(|v| v[..2] == [6, 0x6b]);
    assert_eq!(writes.count(), 1);
    let setup = SETTINGS.iter().position(|v| v[..2] == [5, 0x8e]).unwrap();
    assert!(SETTINGS[..setup].contains(&&[6, 0x6b, 15][..]));
}

#[test]
fn r37_rejoins_distinguish_short_rebase_and_final_lift() {
    for (speed, lost, want) in [
        (20, true, (true,false)),
        (65, true, (false,true)),
        (65, false, (false,false)),
    ] {
        let mut g = Gestures::default();
        for i in 0..=10 {
            let mut frame = three(900, 700 + speed*i, 210);
            if (lost && (5..=6).contains(&i)) || i==10 {frame.slots[0]=None;}
            assert_eq!(g.tuned(i as u64*10,frame,&R27_LIVE),None);
        }
        assert_eq!(g.rejoin_flags(),want);
        assert_eq!(g.tuned(120,up(),&R27_LIVE),Some(Click(Down)));
        assert_eq!(g.rejoin_flags(),(false,false));
    }
}

#[test]
fn swipes_never_press_mouse_even_after_a_short_pause() {
    for (dx, dy, action) in [
        (-50, 0, SwipeLeft),
        (50, 0, SwipeRight),
        (0, -50, Up),
        (0, 50, Down),
    ] {
        for pause in [0, 250] {
            let mut g = Gestures::default();
            assert_eq!(g.tuned(0, three(800, 800, 250), &CFG), None);
            assert_eq!(g.poll_hold(pause), None);
            for i in 1..=3 {
                let f = three(800 + i * dx, 800 + i * dy, 250);
                assert_eq!(g.tuned(pause + 30 * i as u64, f, &CFG), None);
            }
            assert_eq!(g.tuned(pause + 110, up(), &CFG), Some(Click(action)));
            assert_eq!(g.tuned(pause + 120, up(), &CFG), None);
        }
    }
}

#[test]
fn r51_drag_methods_and_lock_are_independent() {
    // Method zero is the pre-R51 wire format.
    for (enabled, method, hold, tap) in [
        (false, 8, false, false),
        (true, 8, true, false),
        (true, 16, false, true),
        (true, 24, true, true),
        (true, 0, true, true),
    ] {
        for lock in [false, true] {
            let mut c = CFG;
            c[0] = (c[0] & !12) | (enabled as u8 * 4) | (lock as u8 * 8);
            c[1] = method | 7;
            let mut g = Gestures::default();
            for t in [0, 110] {
                g.tuned(t, one(500), &c);
                assert_eq!(g.tuned(t + 60, lift(true), &c), Some(Click(Left)));
            }
            for after_tap in [false, true] {
                let starts = if after_tap { tap } else { hold };
                let mut g = Gestures::default();
                if after_tap {
                    g.tuned(0, one(500), &c);
                    assert_eq!(g.tuned(60, lift(true), &c), Some(Click(Left)));
                }
                g.tuned(120, one(500), &c);
                let output = if after_tap {
                    g.tuned(170, Frame { relative: Point(5, 0), ..one(530) }, &c)
                } else {
                    g.tuned(610, Frame { hold: true, ..one(500) }, &c)
                };
                assert_eq!(matches!(output, Some(DragStart(..))), starts);
                if after_tap && !starts {
                    assert_eq!(output, Some(Move(5, 0)));
                }
                assert_eq!(g.tuned(700, up(), &c), (starts && !lock).then_some(Release));
                if starts && lock {
                    g.tuned(850, one(520), &c);
                    assert_eq!(g.tuned(900, lift(true), &c), Some(Release));
                    assert_eq!(g.cancel(), None);
                }
            }
        }
    }
}
