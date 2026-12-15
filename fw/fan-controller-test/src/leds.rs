//! WS2812B chain (48 LEDs) on IO20, through the SN74AHCT125 buffer.
//!
//! The AHCT125 is powered from the 5 V rail, which only exists after the 12 V
//! negotiation. A high level on IO20 while 5 V is missing back-feeds the rail
//! through the buffer input, so the line is held low by [`RgbLine`] from the
//! very start and only handed to the RMT once 5 V is up ([`RgbLine::enable`]).

use esp_hal::{
    Blocking,
    gpio::{Level, Output, OutputConfig, OutputPin},
    peripherals::RMT,
    rmt::Rmt,
    time::Rate,
};
use esp_hal_smartled::{RmtSmartLeds, WS2812B_TIMING, buffer_size, color_order};
use smart_leds::{RGB8, SmartLedsWrite, brightness};

use crate::config::LED_COUNT;

/// RMT pulses needed for the whole chain (24 bits per LED + end markers).
const BUFFER_SIZE: usize = buffer_size::<RGB8>(LED_COUNT);

/// RMT tick rate: 80 MHz gives 12.5 ns resolution for the WS2812B timings.
const RMT_FREQ_MHZ: u32 = 80;

/// The RMT blocks given to the channel. The ESP32-C3 has 2 TX channels of
/// 48 words each; using both for one channel halves the refill interrupts.
const RMT_MEMSIZE: u8 = 2;

type Driver = RmtSmartLeds<'static, BUFFER_SIZE, Blocking, RGB8, color_order::Grb>;

/// Errors from the LED driver.
#[derive(Debug)]
pub enum LedError {
    Rmt(esp_hal::rmt::ConfigError),
    Driver(esp_hal_smartled::Error),
    Write(esp_hal_smartled::AdapterError),
}

/// Data line held low until the 5 V rail is present.
pub struct RgbLine {
    pin: Output<'static>,
    rmt: RMT<'static>,
}

impl RgbLine {
    /// Drives the data line low right away. Call this first thing at boot.
    pub fn hold_low(pin: impl OutputPin + 'static, rmt: RMT<'static>) -> Self {
        Self {
            pin: Output::new(pin, Level::Low, OutputConfig::default()),
            rmt,
        }
    }

    /// Hands the line to the RMT. Only call once the 5 V rail is up.
    pub fn enable(self) -> Result<LedStrip, LedError> {
        let rmt = Rmt::new(self.rmt, Rate::from_mhz(RMT_FREQ_MHZ)).map_err(LedError::Rmt)?;
        let driver = Driver::new_with_memsize(
            WS2812B_TIMING,
            rmt.channel0,
            self.pin,
            RMT_MEMSIZE,
            Rate::from_mhz(RMT_FREQ_MHZ),
        )
        .map_err(LedError::Driver)?;
        Ok(LedStrip { driver })
    }
}

/// The 48-LED chain, ready to receive frames.
pub struct LedStrip {
    driver: Driver,
}

impl LedStrip {
    /// Shows one colour on every LED, scaled by `level` (0-255).
    pub fn fill(&mut self, color: RGB8, level: u8) -> Result<(), LedError> {
        self.show(brightness([color; LED_COUNT].into_iter(), level))
    }

    /// Turns every LED off.
    pub fn clear(&mut self) -> Result<(), LedError> {
        self.fill(RGB8::default(), 0)
    }

    /// Sends a full frame (LED 0 = first LED of fan 1).
    pub fn show(&mut self, frame: impl Iterator<Item = RGB8>) -> Result<(), LedError> {
        self.driver.write(frame).map_err(LedError::Write)
    }
}
