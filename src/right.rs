#![no_std]
#![no_main]

mod gesture;
mod touch_trace;
mod gesture_map;
mod pad_health;
mod radio;

use embassy_executor::Spawner;
use embassy_nrf::gpio::{Input, Level, Output, OutputDrive, Pull};
use embassy_nrf::interrupt::{self, InterruptExt};
use embassy_nrf::peripherals::{
    P0_09, P0_10, P0_11, P0_17, P1_00, P1_06, P1_11, RNG, TWISPI0, USBD,
};
use embassy_nrf::usb::vbus_detect::HardwareVbusDetect;
use embassy_nrf::{bind_interrupts, gpio, rng, saadc, twim, usb};
use embassy_time::{Duration, Timer};

use nrf_mpsl::Flash;
use nrf_sdc::{self as sdc, mpsl};
use panic_halt as _;
use rmk::ble::{SDC_PACKET_SIZE, SDC_RX_BUFFERS, SDC_TX_BUFFERS};
use rmk::config::{DeviceConfig, build_serial_number};

use rmk::debounce::default_debouncer::DefaultDebouncer;
use rmk::futures::future::join3;

use rmk::input_device::adc::{AnalogEventType, NrfAdc};
use rmk::input_device::battery::BatteryProcessor;
use rmk::input_device::rotary_encoder::{ResolutionPhase, RotaryEncoder};
use rmk::matrix::Matrix;
use rmk::run_all;
use rmk::split::peripheral::run_rmk_split_peripheral;
use rmk::storage::new_storage_without_keymap;

use rmk::usb::run_peripheral_usb;
use rmk::watchdog::Nrf52Watchdog;

bind_interrupts!(struct Irqs {
    GPIOTE => gpio::InterruptHandler<P0_09>, gpio::InterruptHandler<P0_10>,
        gpio::InterruptHandler<P1_11>, gpio::InterruptHandler<P1_06>,
        gpio::InterruptHandler<P0_11>, gpio::InterruptHandler<P1_00>, gpio::InterruptHandler<P0_17>;
    USBD => usb::InterruptHandler<USBD>;
    RNG => rng::InterruptHandler<RNG>;
    SAADC => saadc::InterruptHandler;
    TWISPI0 => twim::InterruptHandler<TWISPI0>;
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
    // Match the left controller. RMK forwards BatteryStatus over the split link.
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
    let mut pad = gesture::Pad { bus: i2c, ready };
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
        run_all!(storage, matrix, encoder, pad, battery, battery_processor, watchdog),
        run_rmk_split_peripheral(0, controller, radio::address(0x72)),
        run_peripheral_usb(driver, usb_config),
    )
    .await;
}

#[unsafe(no_mangle)]
static NXRM_IMAGE: [u8; 12] = rmk::split::update::marker(1);
