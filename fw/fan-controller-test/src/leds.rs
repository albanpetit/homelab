//! WS2812B chain (48 LEDs) on IO20, through the SN74AHCT125 buffer.
//!
//! The AHCT125 is powered from the 5 V rail, which only exists after the 12 V
//! negotiation. A high level on IO20 while 5 V is missing back-feeds the rail
//! through the buffer input, so the line is held low by [`RgbLine`] from the
//! very start and only handed to the SPI once 5 V is up ([`RgbLine::enable`]).
//!
//! The WS2812B waveform is produced by SPI2 + DMA rather than the RMT: the
//! whole frame sits in one DMA buffer and is clocked out without any CPU
//! refill, so no bit can be stretched or lost halfway down the chain.
//!
//! Each WS2812B bit is 3 SPI bits. 2.4 MHz requested, the divider gives
//! 80 MHz / 34 = 2.35 MHz, so one SPI bit lasts 425 ns and one LED bit 1.275 us:
//! `0` = `100` (0.425 us high, 0.85 us low), `1` = `110` (0.85 us high,
//! 0.425 us low). These are the WS2812B datasheet values (0.4/0.85 and
//! 0.8/0.45 us, +/-150 ns), with ~100 ns margin on every edge. The previous
//! 4-bit encoding at 3.2 MHz put the low time of a `1` at 0.31 us, at the
//! very edge of the 0.3 us minimum.

use esp_hal::{
    Blocking, dma_rx_buffer, dma_tx_buffer,
    gpio::{Level, Output, OutputConfig, OutputPin},
    peripherals::{DMA_CH0, SPI2},
    spi::{
        Mode,
        master::{Config as SpiConfig, Spi, SpiDma},
    },
    time::Rate,
};
use smart_leds::{RGB8, brightness};

use crate::config::{FAN_COUNT, LED_COUNT, LEDS_PER_FAN};

/// SPI clock requested (the driver rounds it down to 80 MHz / 34 = 2.35 MHz).
const SPI_FREQ_KHZ: u32 = 2_400;

/// SPI bytes per colour byte: 8 data bits x 3 SPI bits.
const BYTES_PER_COLOR: usize = 8 * 3 / 8;

/// SPI bytes per LED (G, R, B).
const BYTES_PER_LED: usize = 3 * BYTES_PER_COLOR;

/// Low time before and after the data, in SPI bytes (100 x 3.4 us = 340 us),
/// longer than the 280 us latch time of recent WS2812B.
const RESET_BYTES: usize = 100;

/// Size of one encoded frame.
const FRAME_BYTES: usize = RESET_BYTES + LED_COUNT * BYTES_PER_LED + RESET_BYTES;

/// Encoding of one colour byte (MSB first) into 3 SPI bytes.
const fn encode_byte(byte: u8) -> [u8; BYTES_PER_COLOR] {
    const ZERO: u32 = 0b100;
    const ONE: u32 = 0b110;
    let mut bits: u32 = 0;
    let mut i = 0;
    while i < 8 {
        let symbol = if byte & (0x80 >> i) != 0 { ONE } else { ZERO };
        bits = (bits << 3) | symbol;
        i += 1;
    }
    [(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]
}

/// Encoding of a byte at 0, used for LEDs that are off.
const OFF: [u8; BYTES_PER_COLOR] = encode_byte(0);

// Checked at compile time: the firmware has no host-side tests.
const _: () = assert!(BYTES_PER_COLOR == 3);
const _: () = {
    let e = encode_byte(0x00); // 100 x 8
    assert!(e[0] == 0x92 && e[1] == 0x49 && e[2] == 0x24);
    let e = encode_byte(0xFF); // 110 x 8
    assert!(e[0] == 0xDB && e[1] == 0x6D && e[2] == 0xB6);
    let e = encode_byte(0x80); // 110 then 100 x 7
    assert!(e[0] == 0xD2 && e[1] == 0x49 && e[2] == 0x24);
    let e = encode_byte(0x01); // 100 x 7 then 110
    assert!(e[0] == 0x92 && e[1] == 0x49 && e[2] == 0x26);
};

/// Errors from the LED driver.
#[derive(Debug)]
pub enum LedError {
    SpiConfig(esp_hal::spi::master::ConfigError),
    Dma(esp_hal::dma::DmaBufError),
    Spi(esp_hal::spi::Error),
    /// The frame has more LEDs than the chain.
    TooManyLeds,
}

/// Data line held low until the 5 V rail is present.
pub struct RgbLine {
    pin: Output<'static>,
    spi: SPI2<'static>,
    dma: DMA_CH0<'static>,
}

impl RgbLine {
    /// Drives the data line low right away. Call this first thing at boot.
    pub fn hold_low(
        pin: impl OutputPin + 'static,
        spi: SPI2<'static>,
        dma: DMA_CH0<'static>,
    ) -> Self {
        Self {
            pin: Output::new(pin, Level::Low, OutputConfig::default()),
            spi,
            dma,
        }
    }

    /// Hands the line to SPI2 (MOSI only). Only call once the 5 V rail is up.
    pub fn enable(self) -> Result<LedStrip, LedError> {
        // The driver only transmits; the RX side gets a minimal buffer.
        let rx = dma_rx_buffer!(32).map_err(LedError::Dma)?;
        let tx = dma_tx_buffer!(FRAME_BYTES).map_err(LedError::Dma)?;

        let spi = Spi::new(
            self.spi,
            SpiConfig::default()
                .with_frequency(Rate::from_khz(SPI_FREQ_KHZ))
                .with_mode(Mode::_0),
        )
        .map_err(LedError::SpiConfig)?
        .with_mosi(self.pin)
        .with_dma(self.dma)
        .with_buffers(rx, tx);

        Ok(LedStrip {
            spi,
            frame: [0; FRAME_BYTES],
        })
    }
}

/// The 48-LED chain, ready to receive frames.
pub struct LedStrip {
    spi: SpiDma<'static, Blocking>,
    /// Encoded frame, reset gaps included (they stay at 0).
    frame: [u8; FRAME_BYTES],
}

impl LedStrip {
    /// Shows one colour on every LED, scaled by `level` (0-255).
    pub fn fill(&mut self, color: RGB8, level: u8) -> Result<(), LedError> {
        self.show(brightness([color; LED_COUNT].into_iter(), level))
    }

    /// Shows one colour per fan ring, scaled by `level` (0-255).
    pub fn fill_per_fan(&mut self, colors: [RGB8; FAN_COUNT], level: u8) -> Result<(), LedError> {
        let frame = colors
            .into_iter()
            .flat_map(|c| core::iter::repeat_n(c, LEDS_PER_FAN));
        self.show(brightness(frame, level))
    }

    /// Turns every LED off.
    pub fn clear(&mut self) -> Result<(), LedError> {
        self.fill(RGB8::default(), 0)
    }

    /// Sends a full frame (LED 0 = first LED of fan 1). Missing LEDs are off.
    pub fn show(&mut self, colors: impl Iterator<Item = RGB8>) -> Result<(), LedError> {
        let data = &mut self.frame[RESET_BYTES..RESET_BYTES + LED_COUNT * BYTES_PER_LED];
        for chunk in data.as_chunks_mut::<BYTES_PER_COLOR>().0 {
            *chunk = OFF;
        }

        for (i, color) in colors.enumerate() {
            let led = data
                .get_mut(i * BYTES_PER_LED..(i + 1) * BYTES_PER_LED)
                .ok_or(LedError::TooManyLeds)?;
            // WS2812B colour order is G, R, B, each byte MSB first.
            for (chunk, byte) in led
                .as_chunks_mut::<BYTES_PER_COLOR>()
                .0
                .iter_mut()
                .zip([color.g, color.r, color.b])
            {
                *chunk = encode_byte(byte);
            }
        }

        self.spi.write(&self.frame).map_err(LedError::Spi)
    }
}
