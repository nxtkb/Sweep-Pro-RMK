#![no_std]
#![no_main]

mod gesture;
mod radio;

use embassy_executor::Spawner;
use embassy_nrf::gpio::{Input, Level, Output, OutputDrive, Pull};
use embassy_nrf::peripherals::{
    P0_09, P0_10, P0_11, P0_17, P1_00, P1_06, P1_11, RNG, TWISPI0, USBD,
};
use embassy_nrf::usb::vbus_detect::HardwareVbusDetect;
use embassy_nrf::{bind_interrupts, gpio, rng, twim, usb};
use embassy_time::{Instant, Timer};
use gesture::{Gestures, Point};
use nrf_mpsl::Flash;
use nrf_sdc::{self as sdc, mpsl};
use panic_halt as _;
use rmk::ble::{SDC_PACKET_SIZE, SDC_RX_BUFFERS, SDC_TX_BUFFERS};
use rmk::config::{DeviceConfig, build_serial_number};
use rmk::core_traits::Runnable;
use rmk::debounce::default_debouncer::DefaultDebouncer;
use rmk::event::{
    Axis, AxisEvent, AxisValType, EventSubscriber, KeyboardEvent, KeyboardEventSource,
    PointingEvent, SubscribableEvent, TouchEvent, TouchPos, publish_event, publish_event_async,
};
use rmk::futures::future::join3;
use rmk::input_device::iqs5xx::{Iqs5xx, Iqs5xxMode};
use rmk::input_device::rotary_encoder::{ResolutionPhase, RotaryEncoder};
use rmk::matrix::Matrix;
use rmk::run_all;
use rmk::split::peripheral::run_rmk_split_peripheral;
use rmk::storage::new_storage_without_keymap;
use rmk::types::action::TouchGesture;
use rmk::usb::run_peripheral_usb;
use rmk::watchdog::Nrf52Watchdog;

bind_interrupts!(struct Irqs {
    GPIOTE => gpio::InterruptHandler<P0_09>, gpio::InterruptHandler<P0_10>,
        gpio::InterruptHandler<P1_11>, gpio::InterruptHandler<P1_06>,
        gpio::InterruptHandler<P0_11>, gpio::InterruptHandler<P1_00>, gpio::InterruptHandler<P0_17>;
    USBD => usb::InterruptHandler<USBD>;
    RNG => rng::InterruptHandler<RNG>;
    TWISPI0 => twim::InterruptHandler<TWISPI0>;
    EGU0_SWI0 => mpsl::LowPrioInterruptHandler;
    CLOCK_POWER => mpsl::ClockInterruptHandler, usb::vbus_detect::InterruptHandler;
    RADIO => mpsl::HighPrioInterruptHandler;
    TIMER0 => mpsl::HighPrioInterruptHandler;
    RTC0 => mpsl::HighPrioInterruptHandler;
});

struct TouchProcessor;

impl Runnable for TouchProcessor {
    async fn run(&mut self) -> ! {
        let mut input = TouchEvent::subscriber();
        let mut gestures = Gestures::default();
        let mut logged_range = None;
        loop {
            let sample = input.next_event().await;
            if sample.max.0 == 0 || sample.max.1 == 0 {
                gestures = Gestures::default();
                continue;
            }
            if Some(sample.max) != logged_range {
                log::info!(
                    "TPS READY raw_x={} raw_y={} mode=RawTouch",
                    sample.max.0,
                    sample.max.1
                );
                gestures = Gestures::default();
                logged_range = Some(sample.max);
            }
            let frame = sample
                .contacts
                .map(|p| p.map(|p| gesture::orient(Point(p.x, p.y), sample.max)));
            match gestures.update(Instant::now().as_millis(), frame) {
                Some(gesture::Output::Move(x, y)) => {
                    let axis = |axis, value| AxisEvent {
                        typ: AxisValType::Rel,
                        axis,
                        value,
                    };
                    publish_event(PointingEvent {
                        device_id: 0,
                        axes: [axis(Axis::X, x), axis(Axis::Y, y), axis(Axis::Z, 0)],
                    });
                }
                Some(gesture::Output::Tap(n)) => {
                    let gesture = if n == 1 {
                        TouchGesture::Tap
                    } else {
                        TouchGesture::TwoFingerTap
                    };
                    let source = KeyboardEventSource::Touch(TouchPos { id: 0, gesture });
                    log::info!("TAP fingers={} over split", n);
                    publish_event_async(KeyboardEvent {
                        pressed: true,
                        source,
                    })
                    .await;
                    Timer::after_millis(12).await;
                    publish_event_async(KeyboardEvent {
                        pressed: false,
                        source,
                    })
                    .await;
                }
                Some(gesture::Output::Pinch {
                    opening,
                    before,
                    after,
                }) => {
                    log::info!(
                        "3F {} spread_sq={} -> {}",
                        if opening { "OPEN" } else { "CLOSE" },
                        before,
                        after
                    );
                }
                Some(gesture::Output::NoPinch(n)) => {
                    log::info!("TOUCH END max_fingers={} no pinch", n)
                }
                None => {}
            }
        }
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_nrf::init(Default::default());
    let mpsl_p =
        mpsl::Peripherals::new(p.RTC0, p.TIMER0, p.TEMP, p.PPI_CH19, p.PPI_CH30, p.PPI_CH31);
    let mpsl = radio::start_mpsl(mpsl_p, spawner);
    let radio_p = sdc::Peripherals::new(
        p.PPI_CH17, p.PPI_CH18, p.PPI_CH20, p.PPI_CH21, p.PPI_CH22, p.PPI_CH23, p.PPI_CH24,
        p.PPI_CH25, p.PPI_CH26, p.PPI_CH27, p.PPI_CH28, p.PPI_CH29,
    );
    let mut rng = rng::Rng::new(p.RNG, Irqs);
    let mut radio_mem = sdc::Mem::<
        {
            rmk::ble::calculate_sdc_memory_size(
                0,
                1,
                SDC_PACKET_SIZE,
                SDC_TX_BUFFERS,
                SDC_RX_BUFFERS,
            )
        },
    >::new();
    let controller = radio::build_sdc(radio_p, &mut rng, mpsl, &mut radio_mem, false).unwrap();
    let flash = Flash::take(mpsl, p.NVMC);
    let mut storage = new_storage_without_keymap(flash, radio::STORAGE).await;

    let rows = [
        Input::new_async(p.P0_09, Irqs, Pull::Down),
        Input::new_async(p.P0_10, Irqs, Pull::Down),
        Input::new_async(p.P1_11, Irqs, Pull::Down),
        Input::new_async(p.P1_06, Irqs, Pull::Down),
    ];
    let cols = [
        Output::new(p.P1_13, Level::Low, OutputDrive::Standard),
        Output::new(p.P1_15, Level::Low, OutputDrive::Standard),
        Output::new(p.P0_02, Level::Low, OutputDrive::Standard),
        Output::new(p.P0_29, Level::Low, OutputDrive::Standard),
        Output::new(p.P0_31, Level::Low, OutputDrive::Standard),
    ];
    let mut matrix = Matrix::<_, _, _, 4, 5, true>::new(rows, cols, DefaultDebouncer::new());
    let mut encoder = RotaryEncoder::with_phase(
        Input::new_async(p.P0_11, Irqs, Pull::Up),
        Input::new_async(p.P1_00, Irqs, Pull::Up),
        ResolutionPhase::new(1, false),
        1,
    );
    let mut reset = Output::new(p.P0_20, Level::Low, OutputDrive::Standard);
    Timer::after_millis(2).await;
    reset.set_high();
    Timer::after_millis(15).await;
    let mut i2c_config = twim::Config::default();
    i2c_config.frequency = twim::Frequency::K400;
    // Required for register bytes stored in flash (nRF EasyDMA reads from RAM).
    let mut tx_ram = [0; 32];
    let i2c = twim::Twim::new(p.TWISPI0, p.P0_22, p.P0_24, Irqs, &mut tx_ram, i2c_config);
    let ready = Input::new_async(p.P0_17, Irqs, Pull::None);
    let mut pad = Iqs5xx::new(0, i2c, Some(ready)).with_mode(Iqs5xxMode::RawTouch);
    let mut touch = TouchProcessor;
    let mut watchdog = Nrf52Watchdog::default_runner(p.WDT);
    let driver = usb::Driver::new(p.USBD, Irqs, HardwareVbusDetect::new(Irqs));
    let usb_config = DeviceConfig {
        vid: 0x1d50,
        pid: 0x615e,
        manufacturer: "NXTKB",
        product_name: "Sweep Pro RMK Right Debug",
        serial_number: build_serial_number("sweep-split-right"),
        ..DeviceConfig::default()
    };
    join3(
        run_all!(storage, matrix, encoder, touch, pad, watchdog),
        run_rmk_split_peripheral(0, controller, radio::address(0x72)),
        run_peripheral_usb(driver, usb_config),
    )
    .await;
}
