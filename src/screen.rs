use core::fmt::Write;

use embassy_futures::select::{Either4, select4};
use embassy_time::{Duration, Ticker, Timer};
use rmk::channel::{BLE_REPORT_CHANNEL, USB_REPORT_CHANNEL};
use rmk::core_traits::Runnable;
use rmk::event::{
    ActionEvent, BatteryAdcEvent, ConnectionStatusChangeEvent, EventSubscriber, LayerChangeEvent,
    LedIndicatorEvent, ModifierEvent, PeripheralConnectedEvent, SubscribableEvent,
};
use rmk::hid::{KeyboardReport, Report};
use rmk::types::action::Action;
use rmk::types::ble::BleState;
use rmk::types::connection::{ConnectionStatus, ConnectionType, UsbState};

use crate::epd::Epd;
use crate::render::{FRAME_SIZE, Frame, VisualState};

#[derive(Clone, Default, PartialEq, Eq)]
struct State {
    connection: ConnectionStatus,
    battery: Option<u8>,
    layer: u8,
    caps: bool,
    mods: u8,
    right_connected: bool,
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
            ble_profile: self.connection.selected,
            battery: self.battery,
            layer: self.layer,
            caps: self.caps,
            mods: self.mods,
            right_connected: self.right_connected,
        }
    }
}

fn screen_battery(raw: u16) -> u8 {
    // Preserve the ZMK VDDH/5 curve on the screen. RMK still reports its own BLE level.
    let millivolts = u32::from(raw) * 3600 / 4096 * 5;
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

impl Runnable for Screen {
    async fn run(&mut self) -> ! {
        let mut layers = LayerChangeEvent::subscriber();
        let mut connection = ConnectionStatusChangeEvent::subscriber();
        let mut battery = BatteryAdcEvent::subscriber();
        let mut leds = LedIndicatorEvent::subscriber();
        let mut modifiers = ModifierEvent::subscriber();
        let mut actions = ActionEvent::subscriber();
        let mut right_link = PeripheralConnectedEvent::subscriber();
        let mut state = State::default();
        let mut previous = None;
        let mut partial_count = 0_u8;
        let mut tick = Ticker::every(Duration::from_millis(250));

        loop {
            let display_events = select4(
                layers.next_event(),
                connection.next_event(),
                battery.next_event(),
                leds.next_event(),
            );
            let input_events = select4(
                modifiers.next_event(),
                actions.next_event(),
                tick.next(),
                right_link.next_event(),
            );
            match embassy_futures::select::select(display_events, input_events).await {
                embassy_futures::select::Either::First(event) => match event {
                    Either4::First(event) => state.layer = event.0,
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
                        log::info!(
                            "SWEEP RIGHT link={}",
                            if event.connected { "up" } else { "down" }
                        );
                    }
                    Either4::Third(_) if previous.as_ref() != Some(&state) => {
                        self.frame.render(state.visual());
                        let partial = previous.is_some() && partial_count < 24;
                        let result = if previous.is_none() {
                            self.epd.reset().await
                        } else {
                            Ok(())
                        };
                        let result = match result {
                            Ok(()) => self.epd.show(&self.frame.0, partial).await,
                            Err(error) => Err(error),
                        };
                        match result {
                            Ok(()) => {
                                previous = Some(state.clone());
                                partial_count = if partial { partial_count + 1 } else { 0 };
                                log::info!("SSD1680 updated");
                            }
                            Err(error) => {
                                previous = None;
                                log::warn!("SSD1680 refresh failed: {:?}", error);
                                Timer::after_secs(3).await;
                                tick.reset();
                            }
                        }
                    }
                    _ => {}
                },
            }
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
