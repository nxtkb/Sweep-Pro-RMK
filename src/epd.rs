use embassy_nrf::gpio::{Input, Output};
use embassy_nrf::{mode::Async, spim::Spim};
use embassy_time::{Duration, Instant, Timer};

use crate::render::FRAME_SIZE;

// Sweep Pro's partial profile, not the LUT for a generic 200x200 SSD1680 panel.
#[rustfmt::skip]
const PARTIAL_LUT: [u8; 153] = [
    0x00, 0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0x80, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0x40, 0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0x00, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0x0f, 0, 0, 0, 0, 0, 0,
    1, 1, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0,
    0x22, 0x22, 0x22, 0x22, 0x22, 0x22, 0, 0, 0,
];

#[derive(Clone, Copy, Debug)]
pub enum Error {
    BusyTimeout,
    Spi,
}

pub struct Epd {
    spi: Spim<'static, Async>,
    cs: Output<'static>,
    dc: Output<'static>,
    reset: Output<'static>,
    busy: Input<'static>,
    profile: Option<bool>,
}

impl Epd {
    pub fn new(
        spi: Spim<'static, Async>,
        cs: Output<'static>,
        dc: Output<'static>,
        reset: Output<'static>,
        busy: Input<'static>,
    ) -> Self {
        Self {
            spi,
            cs,
            dc,
            reset,
            busy,
            profile: None,
        }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.busy.is_high() {
            if Instant::now() >= deadline {
                return Err(Error::BusyTimeout);
            }
            Timer::after_millis(2).await;
        }
        Ok(())
    }

    async fn transfer(&mut self, data: &[u8]) -> Result<(), Error> {
        self.cs.set_low();
        let result = self.spi.write(data).await;
        self.cs.set_high();
        result.map_err(|_| Error::Spi)
    }

    async fn cmd(&mut self, cmd: u8, data: &[u8]) -> Result<(), Error> {
        self.ready().await?;
        self.dc.set_low();
        self.transfer(&[cmd]).await?;
        if !data.is_empty() {
            self.dc.set_high();
            self.transfer(data).await?;
        }
        Ok(())
    }

    pub async fn reset(&mut self) -> Result<(), Error> {
        self.profile = None;
        self.reset.set_low();
        Timer::after_millis(10).await;
        self.reset.set_high();
        Timer::after_millis(10).await;
        self.ready().await
    }

    async fn profile(&mut self, partial: bool) -> Result<(), Error> {
        if self.profile == Some(partial) {
            return Ok(());
        }
        self.profile = None;
        self.cmd(0x12, &[]).await?;
        Timer::after_millis(2).await;
        self.cmd(0x01, &[151, 0, 0]).await?;
        if partial {
            self.cmd(0x32, &PARTIAL_LUT).await?;
            self.cmd(0x3a, &[0x1a]).await?;
            self.cmd(0x3b, &[0x08]).await?;
            self.cmd(0x2c, &[0x22]).await?;
        } else {
            self.cmd(0x18, &[0x80]).await?;
        }
        self.cmd(0x3c, &[0x05]).await?;
        // X and Y both decrement. This is the ZMK ROTATED_90 address order.
        self.cmd(0x11, &[0]).await?;
        self.profile = Some(partial);
        Ok(())
    }

    async fn write_frame(&mut self, command: u8, frame: &[u8; FRAME_SIZE]) -> Result<(), Error> {
        self.cmd(0x44, &[18, 0]).await?;
        self.cmd(0x45, &[151, 0, 0, 0]).await?;
        self.cmd(0x4e, &[18]).await?;
        self.cmd(0x4f, &[151, 0]).await?;
        self.cmd(command, frame).await
    }

    pub async fn show(&mut self, frame: &[u8; FRAME_SIZE], partial: bool) -> Result<(), Error> {
        self.profile(partial).await?;
        self.write_frame(0x24, frame).await?;
        if !partial {
            self.write_frame(0x26, frame).await?;
        }
        self.cmd(0x22, &[if partial { 0xcf } else { 0xf7 }]).await?;
        self.cmd(0x20, &[]).await?;
        Timer::after_millis(5).await;
        self.ready().await?;
        if partial {
            // The controller swaps its current and old planes on partial refresh.
            self.write_frame(0x24, frame).await?;
        }
        Ok(())
    }
}
