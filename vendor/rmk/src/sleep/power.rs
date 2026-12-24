// Single peripheral, with independent local USB controllers. Never use the
// mirrored ConnectionStatus on the peripheral to infer its own power source.
use crate::event::{SleepStateEvent, publish_event};
use core::sync::atomic::{AtomicBool, Ordering};
use embassy_sync::signal::Signal;
use rmk_types::connection::UsbState;

static POWERED: AtomicBool = AtomicBool::new(false);
static SUSPENDED: AtomicBool = AtomicBool::new(false);
static IDLE: AtomicBool = AtomicBool::new(false);
pub(crate) static POWER_CHANGE: Signal<crate::RawMutex, bool> = Signal::new();
pub(crate) static IDLE_CHANGE: Signal<crate::RawMutex, bool> = Signal::new();
pub(crate) static LINK_CHANGE: Signal<crate::RawMutex, bool> = Signal::new();

pub fn usb_awake() -> bool {
    POWERED.load(Ordering::Acquire)
}

pub(crate) fn usb_change(state: UsbState) {
    // Enabled includes charge-only cables. A configured host suspending its
    // bus is different: respect the host's explicit suspend request.
    let on = matches!(state, UsbState::Enabled | UsbState::Configured);
    let suspended = state == UsbState::Suspended;
    let was_suspended = SUSPENDED.swap(suspended, Ordering::AcqRel);
    if POWERED.swap(on, Ordering::AcqRel) != on || was_suspended != suspended {
        // Unplugging a suspended host also restarts the battery idle timer.
        POWER_CHANGE.signal(suspended);
        if suspended {
            super::request_sleep();
        } else {
            super::report_activity();
        }
    }
}

pub(crate) fn idle() -> bool {
    IDLE.load(Ordering::Acquire)
}

pub(crate) fn central_idle(value: bool) {
    IDLE.store(value, Ordering::Release);
    IDLE_CHANGE.signal(value);
    if !value {
        LINK_CHANGE.signal(false);
    }
    local_sleep(value);
}

// The central sends an idle hint. The peripheral returns its actual sleep
// state using the same message in the reverse direction, preserving the ABI.
pub(crate) fn local_sleep(requested: bool) -> bool {
    let sleeping = requested && !usb_awake();
    if crate::state::SLEEPING_STATE.swap(sleeping, Ordering::AcqRel) != sleeping {
        publish_event(SleepStateEvent::new(sleeping));
    }
    sleeping
}
