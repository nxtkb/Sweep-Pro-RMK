use embassy_nrf::gpio::{Input, Output};
use embassy_time::{Duration, Instant, Timer};

use crate::render::{FRAME_SIZE, Frame};

// Sweep Pro's partial profile, not the LUT for a generic 200x200 SSD1680 panel.
#[rustfmt::skip]
const PARTIAL_LUT: [u8; 153] = [
    0x00, 0x50, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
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
}

pub struct Epd {
    _power: Output<'static>,
    clk: Output<'static>,
    din: Output<'static>,
    cs: Output<'static>,
    dc: Output<'static>,
    reset: Output<'static>,
    busy: Input<'static>,
}

impl Epd {
    pub fn new(
        _power: Output<'static>,
        clk: Output<'static>,
        din: Output<'static>,
        cs: Output<'static>,
        dc: Output<'static>,
        reset: Output<'static>,
        busy: Input<'static>,
    ) -> Self {
        Self {
            _power,
            clk,
            din,
            cs,
            dc,
            reset,
            busy,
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

    // Match U3B's mode 0, MSB first, at least 2 us per half cycle on a 64 MHz nRF52840.
    async fn transfer(&mut self, data: &[u8]) {
        let wait = || cortex_m::asm::delay(128);
        wait();
        self.cs.set_low();
        wait();
        for bytes in data.chunks(8) {
            for byte in bytes {
                for bit in (0..8).rev() {
                    if byte & (1 << bit) != 0 {
                        self.din.set_high()
                    } else {
                        self.din.set_low()
                    }
                    wait();
                    self.clk.set_high();
                    wait();
                    self.clk.set_low();
                }
            }
            if bytes.len() == 8 {
                embassy_futures::yield_now().await;
            }
        }
        wait();
        self.cs.set_high();
        wait();
    }

    // BUSY may rise after the final clock. Still respect the minimum time on
    // boards with a missing pulse, but never spin on a stuck-high input.
    async fn pulse(&mut self, rise_ms: u64, timeout_ms: u64) -> Result<u64, Error> {
        let start = Instant::now();
        while !self.busy.is_high() {
            if start.elapsed() >= Duration::from_millis(rise_ms) {
                return Ok(0);
            }
            Timer::after_millis(1).await;
        }
        let raised = Instant::now();
        while self.busy.is_high() {
            if raised.elapsed() >= Duration::from_millis(timeout_ms) {
                return Err(Error::BusyTimeout);
            }
            Timer::after_millis(2).await;
        }
        Ok(raised.elapsed().as_millis().max(1))
    }

    async fn cmd(&mut self, cmd: u8, data: &[u8]) -> Result<(), Error> {
        self.ready().await?;
        self.dc.set_low();
        self.transfer(&[cmd]).await;
        if !data.is_empty() {
            self.dc.set_high();
            self.transfer(data).await;
        }
        Ok(())
    }

    async fn initialize(&mut self) -> Result<(), Error> {
        Timer::after_millis(150).await;
        self.reset.set_low();
        Timer::after_millis(10).await;
        self.reset.set_high();
        let hw = self.pulse(50, 3000).await?;
        log::info!("U3B HW reset BUSY={}ms", hw);
        Timer::after_millis(100).await;
        self.cmd(0x12, &[]).await?;
        let sw = self.pulse(50, 3000).await?;
        log::info!("U3B SW reset BUSY={}ms", sw);
        Timer::after_millis(50).await;
        self.cmd(0x01, &[151, 0, 0]).await?;
        self.cmd(0x18, &[0x80]).await?;
        self.cmd(0x3c, &[0x05]).await?;
        // X and Y both decrement. This is the ZMK ROTATED_90 address order.
        self.cmd(0x11, &[0]).await
    }

    async fn write_frame(&mut self, command: u8, frame: &[u8; FRAME_SIZE]) -> Result<(), Error> {
        self.cmd(0x44, &[18, 0]).await?;
        self.cmd(0x45, &[151, 0, 0, 0]).await?;
        self.cmd(0x4e, &[18]).await?;
        self.cmd(0x4f, &[151, 0]).await?;
        self.cmd(command, frame).await
    }

    pub async fn show(
        &mut self,
        frame: &mut Frame,
        next: &Frame,
        partial: bool,
    ) -> Result<u64, Error> {
        if partial {
            self.cmd(0x32, &PARTIAL_LUT).await?;
            self.write_frame(0x26, &frame.0).await?;
        } else {
            self.initialize().await?;
        }
        frame.0.copy_from_slice(&next.0);
        self.write_frame(0x24, &frame.0).await?;
        if !partial {
            self.write_frame(0x26, &frame.0).await?;
        }
        self.cmd(0x22, &[if partial { 0xcf } else { 0xf7 }]).await?;
        self.cmd(0x20, &[]).await?;
        let start = Instant::now();
        let duration = self.pulse(500, 15000).await?;
        if duration == 0 {
            log::warn!("U3B no refresh BUSY pulse, check panel wiring");
        }
        log::info!("U3B partial={} BUSY={}ms", partial, duration);
        Timer::at(start + Duration::from_millis(if partial { 1050 } else { 4200 })).await;
        self.ready().await?;
        Ok(duration)
    }
}
