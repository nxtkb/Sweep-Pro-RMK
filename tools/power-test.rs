// Host-only harness for the production power policy. Replace just the USB
// enum, signals and event publisher. No radio or hardware is simulated.
extern crate self as embassy_sync;
extern crate self as rmk_types;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
pub struct RawMutex;
pub mod connection {
    #[derive(Clone, Copy, PartialEq)]
    pub enum UsbState {
        Disabled,
        Enabled,
        Configured,
        Suspended,
    }
}
pub mod signal {
    pub struct Signal<M, T>(std::marker::PhantomData<(M, T)>);
    impl<M, T> Signal<M, T> {
        pub const fn new() -> Self {
            Self(std::marker::PhantomData)
        }
        pub fn signal(&self, _: T) {}
    }
}
pub mod state {
    pub static SLEEPING_STATE: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
}
pub mod event {
    pub struct SleepStateEvent;
    impl SleepStateEvent {
        pub fn new(_: bool) -> Self {
            Self
        }
    }
    pub fn publish_event(_: SleepStateEvent) {
        super::EVENTS.fetch_add(1, super::SeqCst);
    }
}
static EVENTS: AtomicUsize = AtomicUsize::new(0);
static SUSPEND: AtomicBool = AtomicBool::new(false);
static WAKE: AtomicUsize = AtomicUsize::new(0);
fn report_activity() {
    WAKE.fetch_add(1, SeqCst);
    SUSPEND.store(false, SeqCst);
}
fn request_sleep() {
    SUSPEND.store(true, SeqCst);
}
#[path = "../vendor/rmk/src/sleep/power.rs"]
mod power;

#[test]
fn plug_unplug_suspend_and_mixed_supply() {
    use connection::UsbState::*;
    use power::*;
    use state::SLEEPING_STATE;
    central_idle(true);
    assert!(idle() && SLEEPING_STATE.load(SeqCst));
    usb_change(Enabled);
    assert_eq!(WAKE.load(SeqCst), 1);
    central_idle(false);
    assert!(!SLEEPING_STATE.load(SeqCst));
    usb_change(Configured);
    assert_eq!(WAKE.load(SeqCst), 1);
    central_idle(true);
    assert!(idle() && !SLEEPING_STATE.load(SeqCst));
    assert_eq!(EVENTS.load(SeqCst), 2);
    usb_change(Suspended);
    assert!(SUSPEND.load(SeqCst));
    assert!(local_sleep(true));
    usb_change(Configured);
    assert!(!SUSPEND.load(SeqCst));
    assert!(!local_sleep(true));
    usb_change(Disabled);
    assert_eq!(WAKE.load(SeqCst), 3);
    central_idle(false);
    usb_change(Configured);
    usb_change(Suspended);
    assert!(SUSPEND.load(SeqCst));
    usb_change(Disabled);
    assert!(!SUSPEND.load(SeqCst));
    assert!(!usb_awake());
    for left in [Enabled, Configured, Disabled] {
        for right in [Enabled, Configured, Disabled] {
            usb_change(left);
            central_idle(true);
            let left_asleep = SLEEPING_STATE.load(SeqCst);
            let hint = idle();
            usb_change(right);
            let right_asleep = local_sleep(hint);
            assert_eq!(
                (left_asleep, right_asleep),
                (left == Disabled, right == Disabled)
            );
            central_idle(false);
            assert!(!SLEEPING_STATE.load(SeqCst));
        }
    }
}
