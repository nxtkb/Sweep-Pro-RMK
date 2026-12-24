#![no_std]
#![no_main]

mod epd;
mod epd_health;
mod epd_timing;
mod gesture_guard;
mod gesture_map;
mod ink;
mod ink_book;
mod ink_wire;
mod keymap;
mod pad_store;
mod radio;
mod render;
mod screen;

use embassy_executor::Spawner;
use embassy_nrf::gpio::{Input, Level, Output, OutputDrive, Pull};
use embassy_nrf::interrupt::{self, InterruptExt};
use embassy_nrf::peripherals::{P0_09, P0_10, P0_11, P1_00, P1_06, P1_11, RNG, USBD};
use embassy_nrf::usb::vbus_detect::HardwareVbusDetect;
use embassy_nrf::{bind_interrupts, gpio, rng, saadc, usb};
use embassy_time::Duration;
use nrf_mpsl::Flash;
use nrf_sdc::{self as sdc, mpsl};
use panic_halt as _;
use rmk::ble::{BleTransport, NUM_HOST_LINKS, SDC_PACKET_SIZE, SDC_RX_BUFFERS, SDC_TX_BUFFERS};
use rmk::config::{DeviceConfig, PositionalConfig, RmkConfig};
use rmk::debounce::default_debouncer::DefaultDebouncer;
use rmk::event::{CursorConfig, PointingMode, ScrollAxis, ScrollConfig};
use rmk::input_device::adc::{AnalogEventType, NrfAdc};
use rmk::input_device::battery::BatteryProcessor;
use rmk::input_device::pointing::{PointingProcessor, PointingProcessorConfig};
use rmk::input_device::rotary_encoder::{ResolutionPhase, RotaryEncoder};
use rmk::keyboard::Keyboard;
use rmk::matrix::Matrix;
use rmk::split::PeripheralMatrixConfig;
use rmk::types::ble::BLE_ADV_NAME_MAX_LEN;
use rmk::usb::UsbTransport;
use rmk::watchdog::Nrf52Watchdog;
use rmk::{KeymapData, initialize_keymap_and_storage, run_all};

const PRODUCT_NAME: &str = "Sweep Pro RMK";
const _: () = assert!(PRODUCT_NAME.len() <= BLE_ADV_NAME_MAX_LEN);

bind_interrupts!(struct Irqs {
    GPIOTE => gpio::InterruptHandler<P0_09>, gpio::InterruptHandler<P0_10>,
        gpio::InterruptHandler<P1_11>, gpio::InterruptHandler<P1_06>,
        gpio::InterruptHandler<P0_11>, gpio::InterruptHandler<P1_00>;
    SPI2 => embassy_nrf::spim::InterruptHandler<embassy_nrf::peripherals::SPI2>;
    USBD => usb::InterruptHandler<USBD>;
    SAADC => saadc::InterruptHandler;
    RNG => rng::InterruptHandler<RNG>;
    EGU0_SWI0 => mpsl::LowPrioInterruptHandler;
    CLOCK_POWER => mpsl::ClockInterruptHandler, usb::vbus_detect::InterruptHandler;
    RADIO => mpsl::HighPrioInterruptHandler;
    TIMER0 => mpsl::HighPrioInterruptHandler;
    RTC0 => mpsl::HighPrioInterruptHandler;
});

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
                1,
                NUM_HOST_LINKS,
                SDC_PACKET_SIZE,
                SDC_TX_BUFFERS,
                SDC_RX_BUFFERS,
            )
        },
    >::new();
    let controller = radio::build_sdc(radio_p, &mut rng, mpsl, &mut radio_mem, true).unwrap();
    let driver = usb::Driver::new(p.USBD, Irqs, HardwareVbusDetect::new(Irqs));
    let flash = Flash::take(mpsl, p.NVMC);
    let shared = embassy_sync::mutex::Mutex::<rmk::RawMutex, _>::new(flash);
    let mut ink = ink::Store::new(&shared);
    ink.restore().await;
    let mut pad_store = pad_store::Store::new(&shared);
    pad_store.restore().await;
    let flash = embassy_embedded_hal::flash::partition::Partition::new(&shared, 0, 0x100000);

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
    let mut matrix = Matrix::<_, _, _, { keymap::ROWS }, { keymap::COLS }, true>::new(
        rows,
        cols,
        DefaultDebouncer::new(),
    );
    let mut encoder = RotaryEncoder::with_phase(
        Input::new_async(p.P0_11, Irqs, Pull::Up),
        Input::new_async(p.P1_00, Irqs, Pull::Up),
        ResolutionPhase::new(1, false),
        0,
    );

    interrupt::SAADC.set_priority(interrupt::Priority::P3);
    let adc = saadc::Saadc::new(
        p.SAADC,
        Irqs,
        saadc::Config::default(),
        [saadc::ChannelConfig::single_ended(saadc::VddhDiv5Input)],
    );
    adc.calibrate().await;
    let mut battery = NrfAdc::new(
        adc,
        [AnalogEventType::Battery],
        [0],
        Duration::from_secs(30),
        None,
    );
    let mut battery_processor = BatteryProcessor::new(1, 5);

    // Standard Sweep Pro matches ZMK sweep_left_display_hw.overlay.
    #[cfg(feature = "sweep-pro-classic")]
    let (cs, dc) = (p.P0_17, p.P0_20);
    #[cfg(not(feature = "sweep-pro-classic"))]
    let (cs, dc) = (p.P0_20, p.P0_17);

    // Keep the Classic/U3B pins, CS and D/C semantics. SPIM2 is dedicated to the panel.
    let power = Output::new(p.P0_13, Level::High, OutputDrive::Standard);
    let panel_cs = Output::new(cs, Level::High, OutputDrive::Standard);
    interrupt::SPI2.set_priority(interrupt::Priority::P3);
    let mut bus = embassy_nrf::spim::Config::default();
    bus.frequency = embassy_nrf::spim::Frequency::M2;
    bus.mode = embassy_nrf::spim::MODE_0;
    bus.bit_order = embassy_nrf::spim::BitOrder::MsbFirst;
    bus.sck_drive = OutputDrive::Standard;
    bus.mosi_drive = OutputDrive::Standard;
    let spi = embassy_nrf::spim::Spim::new_txonly(p.SPI2, p.P0_24, p.P0_22, Irqs, bus);
    let mut screen = screen::Screen::new(epd::Epd::new(
        power,
        spi,
        panel_cs,
        Output::new(dc, Level::High, OutputDrive::Standard),      // DC
        Output::new(p.P1_04, Level::High, OutputDrive::Standard), // RST
        Input::new(p.P0_06, Pull::Down),
    ));

    let config = RmkConfig {
        device_config: DeviceConfig {
            vid: 0x1d50,
            pid: 0x615e,
            manufacturer: "NXTKB",
            product_name: PRODUCT_NAME,
            ..DeviceConfig::default()
        },
        storage_config: radio::STORAGE,
        lock_config: rmk::config::LockConfig {
            unlock_keys: &[(3, 3), (3, 6), (1, 7)],
            insecure: false,
            write_requires_unlock: false,
        },
        ..Default::default()
    };
    let mut data =
        KeymapData::new_with_encoder(keymap::KEYS, keymap::ENCODERS).with_touch(keymap::TOUCH);
    let positions = PositionalConfig::default();
    let mut behavior = keymap::behavior();
    let (keymap, mut storage) = initialize_keymap_and_storage(
        &mut data,
        flash,
        &config.storage_config,
        &mut behavior,
        &positions,
    )
    .await;
    let mut auto_mouse = rmk::AutoMouseLayerRunner::new(&keymap);
    let mut keyboard = Keyboard::new(&keymap);
    let mut wpm = rmk::processor::builtin::wpm::WpmProcessor::new();
    let mut guard = gesture_guard::GestureGuard;
    let unit = ScrollAxis {
        divisor: 1,
        ..Default::default()
    };
    let mut pointing = PointingProcessor::new(
        &keymap,
        PointingProcessorConfig {
            device_id: 0,
            device_scroll: ScrollConfig {
                pan: unit,
                wheel: unit,
            },
            ..Default::default()
        },
    );
    // The right half applies cursor gain only to ordinary movement.
    pointing.set_pointing_mode(PointingMode::Cursor(CursorConfig::default()));
    let host_service = rmk::host::HostService::new(&keymap, &config).with_monitor(ink::monitor);
    let mut builder = UsbTransport::builder(driver, config.device_config.clone());
    static INK_USB: static_cell::StaticCell<ink::Control> = static_cell::StaticCell::new();
    builder.usb_builder().handler(INK_USB.init(ink::Control));
    static PAD_USB: static_cell::StaticCell<pad_store::Control> = static_cell::StaticCell::new();
    builder
        .usb_builder()
        .handler(PAD_USB.init(pad_store::Control));
    let mut usb = builder.build().with_host_service(&host_service);
    let mut ble = BleTransport::new(
        controller,
        radio::address(0x6c),
        config,
        [PeripheralMatrixConfig {
            rows: keymap::ROWS as u8,
            cols: keymap::COLS as u8,
            row_offset: 0,
            col_offset: keymap::COLS as u8,
        }],
    )
    .with_host_service(&host_service);
    let mut watchdog = Nrf52Watchdog::default_runner(p.WDT);
    run_all!(
        ink,
        pad_store,
        screen,
        matrix,
        encoder,
        battery,
        battery_processor,
        storage,
        usb,
        ble,
        keyboard,
        wpm,
        pointing,
        auto_mouse,
        guard,
        watchdog
    )
    .await;
}

#[unsafe(no_mangle)]
static NXRM_IMAGE: [u8; 12] = rmk::split::update::marker(0);
