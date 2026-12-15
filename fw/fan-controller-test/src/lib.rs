//! Bring-up test firmware for the rack fan controller PCB (v1.2.0).
//!
//! The board is an ESP32-C3-MINI-1U powered from USB-C through an AP33772S
//! USB PD sink. The 12 V fan rail (VCC) and the 5 V LED rail only exist once
//! the ESP32 has asked the AP33772S for 12 V over I2C, so the start-up order
//! matters:
//!
//! 1. [`leds::RgbLine`] pulls the WS2812B data line (IO20) low immediately,
//!    so the AHCT125 buffer cannot back-feed the unpowered 5 V rail.
//! 2. [`fans::Fans`] starts the three 25 kHz PWM outputs at the test duty.
//! 3. [`pd::Ap33772s`] negotiates 12 V and waits until VOUT is really there.
//! 4. [`leds::LedStrip`] takes over IO20 and shows a static colour.
//! 5. [`fans::tach_task`] counts tachometer pulses, reported every few seconds.
//!
//! Pin assignment lives in [`board`], tunable values in [`config`].

#![no_std]

pub mod board;
pub mod config;
pub mod fans;
pub mod leds;
pub mod pd;
