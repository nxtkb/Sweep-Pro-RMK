#![allow(dead_code)]
#[path = "../../src/gesture_map.rs"]
mod gesture_map;
#[path = "../../src/keymap.rs"]
mod keymap;
use core::{future::poll_fn, task::Poll};
use embassy_time::{Duration, MockDriver, Timer};
use rmk::{
    channel::USB_REPORT_CHANNEL,
    config::PositionalConfig,
    core_traits::Runnable,
    event::*,
    hid::Report,
    keyboard::Keyboard,
    keymap::{KeyMap, KeymapData},
};
async fn wait(t: u64) {
    Timer::after_millis(t).await;
}
async fn key(row: u8, col: u8, down: bool) {
    publish_event(KeyboardEvent::key(row, col, down));
    wait(35).await;
}
async fn motion(axis: Axis, value: i16) {
    let zero = AxisEvent {
        typ: AxisValType::Rel,
        axis: Axis::Y,
        value: 0,
    };
    publish_event(PointingEvent {
        device_id: 0,
        axes: [
            AxisEvent {
                axis,
                value,
                ..zero
            },
            zero,
            zero,
        ],
    });
    wait(5).await;
}
fn reports() -> Vec<(u8, u8, u8)> {
    let mut out = vec![];
    while let Ok(r) = USB_REPORT_CHANNEL.try_receive() {
        match r {
            Report::MouseReport(r) => out.push((r.buttons, 0, 0)),
            Report::KeyboardReport(r) => out.push((0, r.modifier, r.keycodes[0])),
            other => panic!("{other:?}"),
        }
    }
    println!("{out:?}");
    out
}
async fn run(os: u8) {
    let mut keys = keymap::KEYS;
    keys[6][0][1] = rmk::k!(B);
    let mut data = KeymapData::new_with_encoder(keys, keymap::ENCODERS).with_touch(keymap::TOUCH);
    let mut config = keymap::behavior();
    config.default_layer = os;
    // Exercise the last available combo slot without changing the board defaults.
    assert_eq!(config.combo.combos.len(), 32);
    assert!(config.combo.combos[31].is_none());
    config.combo.combos.swap(os as usize, 31);
    let pos = PositionalConfig::default();
    let map = KeyMap::new(&mut data, &mut config, &pos).await;
    let mut k = Keyboard::new(&map);
    let mut a = rmk::AutoMouseLayerRunner::new(&map);
    let tests = async {
        rmk::state::set_usb_state(rmk::types::connection::UsbState::Configured);
        wait(300).await;
        USB_REPORT_CHANNEL.clear();
        // X must send only a keyboard press and release even beyond the old hold timeout.
        for hold_ms in [0, 750] {
            key(2, 1, true).await;
            assert_eq!(reports(), vec![(0, 0, 0x1b)]);
            wait(hold_ms).await;
            assert!(reports().is_empty());
            key(2, 1, false).await;
            assert_eq!(reports(), vec![(0, 0, 0)]);
        }
        println!("plain X tap and hold passed on OS {os}");
        wait(300).await;
        for (col, down) in [(2, true), (3, true), (3, false), (2, false)] {
            publish_event(KeyboardEvent::key(1, col, down));
            wait(8).await;
        }
        wait(300).await;
        assert_eq!(reports(), vec![(1, 0, 0), (0, 0, 0)]);
        println!("slot 32 D+F passed on OS {os}");
        motion(Axis::V, 15).await;
        motion(Axis::H, -8).await;
        motion(Axis::X, 1).await;
        assert_eq!(map.active_layer(), os);
        motion(Axis::X, -2).await;
        assert_eq!(map.active_layer(), 6);
        for (i, button) in [8, 4, 1, 2, 16].into_iter().enumerate() {
            key(1, i as u8, true).await;
            if i == 2 {
                wait(1250).await;
                assert_eq!(map.active_layer(), 6);
            }
            if i == 3 {
                assert!(reports().is_empty());
            }
            key(1, i as u8, false).await;
            wait(60).await;
            assert_eq!(reports(), vec![(button, 0, 0), (0, 0, 0)]);
        }
        wait(650).await;
        assert_eq!(map.active_layer(), os);
        let modifier = if os == 1 { 1 } else { 8 };
        motion(Axis::Y, 3).await;
        key(1, 3, true).await;
        wait(260).await;
        assert!(reports().contains(&(0, modifier, 0)));
        key(1, 3, false).await;
        assert_eq!(reports().last(), Some(&(0, 0, 0)));
        for (r, c, usage) in [
            (2, 2, 6),
            (2, 3, 25),
            (1, 0, 4),
            (1, 1, 22),
            (1, 2, 7),
            (1, 4, 10),
        ] {
            wait(400).await;
            motion(Axis::X, 6).await;
            assert_eq!(map.active_layer(), 6);
            key(1, 3, true).await;
            key(r, c, true).await;
            key(r, c, false).await;
            key(1, 3, false).await;
            wait(300).await;
            let v = reports();
            assert!(v.contains(&(0, modifier, usage)));
            assert!(v.iter().all(|x| x.0 == 0));
            assert_eq!(v.last(), Some(&(0, 0, 0)));
            assert_eq!(map.active_layer(), os);
        }
        motion(Axis::X, 8).await;
        key(0, 1, true).await;
        key(0, 1, false).await;
        assert!(reports().contains(&(0, 0, 5)));
        wait(750).await;
        motion(Axis::X, 8).await;
        key(0, 0, true).await;
        key(0, 0, false).await;
        assert_eq!(map.active_layer(), os);
        assert!(reports().contains(&(0, 0, 20)));
        wait(350).await;
        key(3, 3, true).await;
        wait(320).await;
        assert_eq!(map.active_layer(), 3);
        motion(Axis::X, 5).await;
        assert_eq!(map.active_layer(), 3);
        key(3, 5, true).await;
        key(3, 5, false).await;
        key(3, 3, false).await;
        wait(450).await;
        motion(Axis::X, 9).await;
        assert_eq!(map.active_layer(), 5);
        key(0, 0, true).await;
        key(0, 0, false).await;
        wait(400).await;
        assert_eq!(map.active_layer(), os);
        let mut cfg = rmk::split::pad::get();
        cfg[47] = 2;
        rmk::split::pad::apply(cfg);
        motion(Axis::X, 9).await;
        assert_eq!(map.active_layer(), os);
        cfg[47] = 1 + 80 + 16;
        rmk::split::pad::apply(cfg);
        motion(Axis::X, 1).await;
        assert_eq!(map.active_layer(), 6);
        wait(250).await;
        assert_eq!(map.active_layer(), os);
        motion(Axis::Y, 1).await;
        assert_eq!(map.active_layer(), 6);
        cfg[47] = 2;
        rmk::split::pad::apply(cfg);
        wait(55).await;
        assert_eq!(map.active_layer(), os);
        cfg[47] = 1;
        rmk::split::pad::apply(cfg);
        motion(Axis::X, 3).await;
        for _ in 0..2 {
            key(1, 3, true).await;
            key(1, 3, false).await;
            wait(40).await;
        }
        assert_eq!(reports(), vec![(2, 0, 0), (0, 0, 0), (2, 0, 0), (0, 0, 0)]);
        wait(800).await;
        key(1, 3, true).await;
        key(1, 3, false).await;
        wait(270).await;
        assert!(reports().contains(&(0, 0, 9)));
        println!("OS {os} passed");
    };
    embassy_futures::select::select3(k.run(), a.run(), tests).await;
}
fn main() {
    let os = std::env::args()
        .nth(1)
        .unwrap_or("0".into())
        .parse()
        .unwrap();
    let mut test = std::pin::pin!(run(os));
    let mut ticks = 0;
    embassy_futures::block_on(poll_fn(|cx| {
        ticks += 1;
        assert!(ticks < 30000);
        MockDriver::get().advance(Duration::from_millis(1));
        match test.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(()),
            _ => Poll::Pending,
        }
    }))
}
