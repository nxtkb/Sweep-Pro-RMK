use core::fmt::Write;

use embassy_futures::select::{Either4, select4};
use embassy_time::{Duration, Instant, Timer};
use rmk::channel::{BLE_REPORT_CHANNEL, USB_REPORT_CHANNEL};
use rmk::core_traits::Runnable;
use rmk::event::{
    ActionEvent, BatteryAdcEvent, ConnectionStatusChangeEvent, EventSubscriber, LayerChangeEvent,
    LedIndicatorEvent, ModifierEvent, PeripheralBatteryEvent, PeripheralConnectedEvent,
    SubscribableEvent,
};
use rmk::hid::{KeyboardReport, Report};
use rmk::types::action::Action;
use rmk::types::battery::{BatteryStatus, ChargeState};
use rmk::types::ble::BleState;
use rmk::types::connection::{ConnectionStatus, ConnectionType, UsbState};

use crate::epd::Epd;
use crate::render::{FRAME_SIZE, Frame, VisualState};

const PARTIAL_LIMIT: u8 = 40;

#[derive(Clone, Default, PartialEq, Eq)]
struct State {
    connection: ConnectionStatus,
    battery: Option<u8>,
    layer: u8,
    caps: bool,
    mods: u8,
    right_connected: bool,
    right_battery: Option<u8>,
    right_charging: bool,
}

impl State {
    fn visual(&self) -> VisualState {
        VisualState {
            usb: self.connection.usb != UsbState::Disabled,
            usb_selected: self
                .connection
                .decide_active()
                .unwrap_or(self.connection.preferred)
                == ConnectionType::Usb,
            ble_connected: self.connection.selected_profile().state == BleState::Connected,
            ble_bonded: self.connection.selected_profile().bonded,
            right_battery: self.right_battery,
            right_charging: self.right_charging,
            ble_profile: self.connection.selected,
            online: self
                .connection
                .ble
                .iter()
                .enumerate()
                .fold(0u8, |m, (i, v)| {
                    m | (((v.state == BleState::Connected) as u8) << i)
                }),
            battery: self.battery,
            layer: self.layer,
            caps: self.caps,
            mods: self.mods,
            right_connected: self.right_connected,
        }
    }
}

fn screen_battery(input_mv: u16) -> u8 {
    // Preserve the ZMK VDDH/5 curve on the screen. RMK still reports its own BLE level.
    let millivolts = u32::from(input_mv) * 5;
    match millivolts {
        0..=3450 => 0,
        4200.. => 100,
        _ => (millivolts * 2 / 15 - 459) as u8,
    }
}

pub struct Screen {
    epd: Epd,
    frame: Frame,
}

impl Screen {
    pub const fn new(epd: Epd) -> Self {
        Self {
            epd,
            frame: Frame([0xff; FRAME_SIZE]),
        }
    }
}

// Hold only the latest state. Collect events even while the panel is busy.
static NEXT: embassy_sync::signal::Signal<rmk::RawMutex, (VisualState, Instant)> =
    embassy_sync::signal::Signal::new();

impl Runnable for Screen {
    async fn run(&mut self) -> ! {
        embassy_futures::join::join(events(), self.worker()).await;
        unreachable!()
    }
}

impl Screen {
    async fn worker(&mut self) -> ! {
        Timer::after_millis(500).await;
        let mut valid = false;
        let (mut state, mut requested) = NEXT.wait().await;
        let mut next = Frame([255; FRAME_SIZE]);
        let mut partial_count = 0u8;
        let mut notice = crate::pairing_notice::Notice::default();
        loop {
            // A change queued during BUSY has already waited. Do not add
            // another debounce period when the panel becomes free.
            let due_at = requested + Duration::from_millis(12);
            if Instant::now() < due_at {
                Timer::at(due_at).await;
            }
            let mut deadline = None;
            for attempt in 0..3 {
                if let Some(latest) = NEXT.try_take() {
                    (state, requested) = latest;
                }
                let rendering = Instant::now();
                deadline = notice.draw(
                    &mut next, state, rendering.as_millis(), rmk::ble::routes::pairing_notice(),
                ).or_else(|| crate::ink::draw(&mut next, state));
                if valid && self.frame.0 == next.0 {
                    break;
                }
                let partial = valid && partial_count < PARTIAL_LIMIT;
                let writing = Instant::now();
                let queue = (rendering - requested).as_millis() as u32;
                let draw = (writing - rendering).as_millis() as u32;
                match self.epd.show(&mut self.frame, &next, partial).await {
                    Ok((pulse_ms, prepare_ms)) => {
                        record_time(
                            partial,
                            true,
                            [
                                queue,
                                draw,
                                prepare_ms as u32,
                                pulse_ms as u32,
                                requested.elapsed().as_millis() as u32,
                            ],
                        );
                        // A missing pulse is diagnostic only. Keep existing refresh timing and retries.
                        crate::epd_health::record(Some(pulse_ms));
                        valid = true;
                        partial_count = if partial { partial_count + 1 } else { 0 };
                        break;
                    }
                    Err(error) => {
                        record_time(
                            partial,
                            false,
                            [queue, draw, 0, 0, requested.elapsed().as_millis() as u32],
                        );
                        crate::epd_health::record(None);
                        valid = false;
                        log::warn!("U3B refresh attempt {} failed: {:?}", attempt + 1, error);
                        if attempt < 2 {
                            Timer::after_secs(2).await;
                        }
                    }
                }
            }
            // Absolute deadline includes the time spent refreshing the panel.
            // Includes sensor status expiry when the trackpad page is visible.
            let due = async {
                match deadline {
                    Some(ms) => Timer::at(embassy_time::Instant::from_millis(ms)).await,
                    None => core::future::pending::<()>().await,
                }
            };
            if let Either4::First(latest) = select4(
                NEXT.wait(),
                embassy_futures::select::select(
                    crate::ink::CHANGED.wait(), rmk::ble::routes::PAIRING_CHANGED.wait(),
                ),
                due,
                rmk::split::pad::DISPLAY.wait(),
            )
            .await
            {
                (state, requested) = latest;
            } else {
                requested = Instant::now();
            }
        }
    }
}
async fn events() -> ! {
    let mut layers = LayerChangeEvent::subscriber();
    let mut connection = ConnectionStatusChangeEvent::subscriber();
    let mut battery = BatteryAdcEvent::subscriber();
    let mut leds = LedIndicatorEvent::subscriber();
    let mut modifiers = ModifierEvent::subscriber();
    let mut actions = ActionEvent::subscriber();
    let mut right_link = PeripheralConnectedEvent::subscriber();
    let mut state = State::default();
    let mut right_battery = PeripheralBatteryEvent::subscriber();
    let mut auto_due = None;
    let mut sent = state.visual();
    NEXT.signal((sent, Instant::now()));
    loop {
        let display_events = select4(
            async {
                if let Some(deadline) = auto_due {
                    embassy_time::with_deadline(deadline, layers.next_event())
                        .await
                        .ok()
                } else {
                    Some(layers.next_event().await)
                }
            },
            connection.next_event(),
            battery.next_event(),
            leds.next_event(),
        );
        let input_events = select4(
            modifiers.next_event(),
            actions.next_event(),
            right_battery.next_event(),
            right_link.next_event(),
        );
        match embassy_futures::select::select(display_events, input_events).await {
            embassy_futures::select::Either::First(event) => match event {
                // Reuse the mouse icon for sustained pointer activity only.
                Either4::First(Some(event)) if event.0 == 6 => {
                    auto_due.get_or_insert_with(|| {
                        embassy_time::Instant::now() + Duration::from_secs(1)
                    });
                }
                Either4::First(event) => {
                    auto_due = None;
                    state.layer = event.map_or(5, |v| v.0);
                }
                Either4::Second(event) => state.connection = event.0,
                Either4::Third(event) => state.battery = Some(screen_battery(event.0)),
                Either4::Fourth(event) => state.caps = event.0.caps_lock(),
            },
            embassy_futures::select::Either::Second(event) => match event {
                Either4::First(event) => state.mods = event.modifier.into_bits(),
                Either4::Second(event)
                    if event.keyboard_event.pressed
                        && event.action == Action::User(crate::keymap::REPORT_ID) =>
                {
                    report_status(&state).await;
                }
                Either4::Fourth(event) if event.id == 0 => {
                    state.right_connected = event.connected;
                    if !event.connected {
                        state.right_battery = None;
                        state.right_charging = false;
                    }
                    log::info!(
                        "SWEEP RIGHT link={}",
                        if event.connected { "up" } else { "down" }
                    );
                }
                Either4::Third(event) if event.id == 0 => {
                    (state.right_battery, state.right_charging) = match event.state.0 {
                        BatteryStatus::Available {
                            charge_state,
                            level,
                        } => (level, charge_state == ChargeState::Charging),
                        BatteryStatus::Unavailable => (None, false),
                    };
                }
                _ => {}
            },
        }
        let next = state.visual();
        if next != sent {
            NEXT.signal((next, Instant::now()));
            sent = next;
        }
    }
}

async fn report_status(state: &State) {
    let transport = state.connection.decide_active();
    let Some(transport) = transport else { return };
    let mut text = rmk::heapless::String::<96>::new();
    let _ = write!(
        text,
        "Battery: [left: {}%] right: {} endpoint: ",
        state.battery.unwrap_or(0),
        if state.right_connected {
            "connected"
        } else {
            "disconnected"
        }
    );
    match transport {
        ConnectionType::Usb => {
            let _ = text.push_str("usb");
        }
        ConnectionType::Ble => {
            let _ = write!(text, "ble {} ok", state.connection.selected + 1);
        }
    }

    let channel = match transport {
        ConnectionType::Usb => &USB_REPORT_CHANNEL,
        ConnectionType::Ble => &BLE_REPORT_CHANNEL,
    };
    for c in text.bytes() {
        let (hid, modifier) = match c {
            b'a'..=b'z' => (4 + c - b'a', 0),
            b'A'..=b'Z' => (4 + c - b'A', 2),
            b'1'..=b'9' => (30 + c - b'1', 0),
            b'0' => (39, 0),
            b' ' => (44, 0),
            b':' => (51, 2),
            b'%' => (34, 2),
            b',' => (54, 0),
            b'[' => (47, 0),
            b']' => (48, 0),
            _ => continue,
        };
        let press = KeyboardReport {
            modifier,
            keycodes: [hid, 0, 0, 0, 0, 0],
            ..Default::default()
        };
        if embassy_time::with_timeout(
            Duration::from_millis(100),
            channel.send(Report::KeyboardReport(press)),
        )
        .await
        .is_err()
        {
            return;
        }
        Timer::after_millis(10).await;
        if embassy_time::with_timeout(
            Duration::from_millis(100),
            channel.send(Report::KeyboardReport(KeyboardReport::default())),
        )
        .await
        .is_err()
        {
            return;
        }
        Timer::after_millis(10).await;
    }
}

use crate::epd_timing::{History, PACKET};
use core::cell::RefCell;
use embassy_sync::blocking_mutex::Mutex;

static TIMES: Mutex<rmk::RawMutex, RefCell<History>> = Mutex::new(RefCell::new(History::new()));

fn record_time(partial: bool, ok: bool, times: [u32; 5]) {
    TIMES.lock(|store| store.borrow_mut().record(partial, ok, times));
}

pub fn read_time(slot: usize) -> [u8; PACKET] {
    TIMES.lock(|store| store.borrow().read(slot))
}
