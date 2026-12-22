use embassy_executor::Spawner;
use embassy_nrf::{mode::Async, pac, rng};
use nrf_sdc::{self as sdc, mpsl};
use rmk::ble::{SDC_PACKET_SIZE, SDC_RX_BUFFERS, SDC_TX_BUFFERS};
use rmk::config::StorageConfig;
use static_cell::StaticCell;

pub const STORAGE: StorageConfig = StorageConfig {
    start_addr: 0xe8000,
    num_sectors: 4,
    clear_storage: false,
    clear_layout: false,
};

#[embassy_executor::task]
async fn mpsl_task(mpsl: &'static mpsl::MultiprotocolServiceLayer<'static>) -> ! {
    mpsl.run().await
}

pub fn start_mpsl(
    peripherals: mpsl::Peripherals<'static>,
    spawner: Spawner,
) -> &'static mpsl::MultiprotocolServiceLayer<'static> {
    static MPSL: StaticCell<mpsl::MultiprotocolServiceLayer<'static>> = StaticCell::new();
    static SESSIONS: StaticCell<mpsl::SessionMem<1>> = StaticCell::new();
    let clock = mpsl::raw::mpsl_clock_lfclk_cfg_t {
        source: mpsl::raw::MPSL_CLOCK_LF_SRC_RC as u8,
        rc_ctiv: mpsl::raw::MPSL_RECOMMENDED_RC_CTIV as u8,
        rc_temp_ctiv: mpsl::raw::MPSL_RECOMMENDED_RC_TEMP_CTIV as u8,
        accuracy_ppm: 500,
        skip_wait_lfclk_started: mpsl::raw::MPSL_DEFAULT_SKIP_WAIT_LFCLK_STARTED != 0,
    };
    let mpsl = MPSL.init(
        mpsl::MultiprotocolServiceLayer::with_timeslots(
            peripherals,
            crate::Irqs,
            clock,
            SESSIONS.init(mpsl::SessionMem::new()),
        )
        .unwrap(),
    );
    spawner.spawn(mpsl_task(mpsl).unwrap());
    mpsl
}

pub fn build_sdc<'d, const N: usize>(
    pins: sdc::Peripherals<'d>,
    rng: &'d mut rng::Rng<Async>,
    mpsl: &'d mpsl::MultiprotocolServiceLayer,
    mem: &'d mut sdc::Mem<N>,
    central: bool,
) -> Result<sdc::SoftdeviceController<'d>, sdc::Error> {
    let mut builder = sdc::Builder::new()?
        .support_ext_adv()
        .support_peripheral()
        .support_dle_peripheral()
        .support_phy_update_peripheral()
        .support_le_2m_phy();
    if central {
        builder = builder
            .support_ext_central()
            .support_dle_central()
            .support_phy_update_central();
    }
    builder
        .central_count(u8::from(central))?
        .peripheral_count(if central {
            rmk::ble::NUM_HOST_LINKS as u8
        } else {
            1
        })?
        .buffer_cfg(
            SDC_PACKET_SIZE as u16,
            SDC_PACKET_SIZE as u16,
            SDC_TX_BUFFERS,
            SDC_RX_BUFFERS,
        )?
        .build(pins, rng, mpsl, mem)
}

pub fn address(role_salt: u8) -> [u8; 6] {
    let ficr = pac::FICR;
    let id = u64::from(ficr.deviceid(1).read()) << 32 | u64::from(ficr.deviceid(0).read());
    // Keep the saved split identities separate from the standalone firmware.
    let mut bytes = (id | 0x0000_c000_0000_0000).to_le_bytes();
    bytes[4] ^= role_salt;
    bytes[..6].try_into().unwrap()
}
