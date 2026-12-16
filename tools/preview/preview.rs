mod legacy;
#[path = "../../src/render.rs"]
mod render;
#[path = "../../src/screen_assets.rs"]
mod screen_assets;
use render::{FRAME_SIZE, Frame, SIDE, STRIDE, VisualState};
use std::cell::RefCell;
thread_local! {static BUFFER: RefCell<[u8;FRAME_SIZE]> = const {RefCell::new([255; FRAME_SIZE])};}

pub fn snapshot(
    flags: u8,
    profile: u8,
    battery: u8,
    layer: u8,
    mods: u8,
    right: u8,
) -> [u8; FRAME_SIZE] {
    let s = VisualState {
        usb: flags & 1 != 0,
        usb_selected: flags & 2 != 0,
        ble_connected: flags & 4 != 0,
        ble_bonded: flags & 32 != 0,
        caps: flags & 8 != 0,
        right_connected: flags & 16 != 0,
        right_charging: flags & 64 != 0,
        right_battery: (right <= 100).then_some(right),
        battery: (battery <= 100).then_some(battery),
        ble_profile: profile.min(4),
        layer,
        mods,
    };
    if flags & 128 != 0 {
        let mut f = legacy::Frame([255; FRAME_SIZE]);
        f.render(legacy::VisualState {
            usb: s.usb,
            usb_selected: s.usb_selected,
            ble_connected: s.ble_connected,
            ble_profile: s.ble_profile,
            battery: s.battery,
            layer,
            caps: s.caps,
            mods,
            right_connected: s.right_connected,
        });
        return f.0;
    }
    let mut f = Frame([255; FRAME_SIZE]);
    f.render(s);
    f.0
}
#[unsafe(no_mangle)]
pub extern "C" fn render_frame(
    flags: u8,
    profile: u8,
    battery: u8,
    layer: u8,
    mods: u8,
    right: u8,
) -> *const u8 {
    BUFFER.with(|b| {
        let mut f = b.borrow_mut();
        *f = snapshot(flags, profile, battery, layer, mods, right);
        f.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn side() -> usize {
    SIDE
}
#[unsafe(no_mangle)]
pub extern "C" fn stride() -> usize {
    STRIDE
}
