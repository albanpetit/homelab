//! Fan PWM (LEDC, 25 kHz) and tachometer measurement.
//!
//! Each PWM GPIO drives a 2N7002 that pulls the fan PWM wire low, so the
//! output is inverted: a fan duty of `d` % needs a gate duty of `100 - d` %.
//! With the gate off (GPIO low or floating, 10k pull-down) the fan sees its
//! own pull-up and runs at full speed, which is the safe default.
//!
//! The ESP32-C3 has no pulse counter (PCNT), so tachometer edges are counted
//! by one async task per fan using GPIO interrupts. At 2 pulses per revolution
//! and under 2 000 RPM this is below 70 interrupts per second per fan.
//! The counters use `portable-atomic`: the C3 core (RV32IMC) has no atomic
//! read-modify-write instructions.

use portable_atomic::{AtomicU32, Ordering};

use embassy_time::Instant;
use esp_hal::{
    gpio::{DriveMode, Input, InputConfig, InputPin, OutputPin, Pull},
    ledc::{
        LSGlobalClkSource, Ledc, LowSpeed,
        channel::{self, Channel, ChannelIFace},
        timer::{self, Timer, TimerIFace},
    },
    peripherals::LEDC,
    time::Rate,
};
use static_cell::StaticCell;

use crate::config::{FAN_COUNT, FAN_PWM_FREQ_HZ, FAN_TACH_PULSES_PER_REV};

/// Pulses counted by each tachometer task since boot.
static TACH_PULSES: [AtomicU32; FAN_COUNT] = [const { AtomicU32::new(0) }; FAN_COUNT];

static LEDC_TIMER: StaticCell<Timer<'static, LowSpeed>> = StaticCell::new();

/// Errors while configuring the PWM outputs.
#[derive(Debug)]
pub enum FanError {
    Timer(timer::Error),
    Channel(channel::Error),
}

impl From<timer::Error> for FanError {
    fn from(e: timer::Error) -> Self {
        Self::Timer(e)
    }
}

impl From<channel::Error> for FanError {
    fn from(e: channel::Error) -> Self {
        Self::Channel(e)
    }
}

/// The three PWM outputs, sharing one LEDC timer.
pub struct Fans {
    channels: [Channel<'static, LowSpeed>; FAN_COUNT],
}

impl Fans {
    /// Configures the LEDC timer at 25 kHz and one channel per fan, starting
    /// at `initial_duty_pct` (fan duty, already corrected for the inversion).
    pub fn new(
        ledc: LEDC<'static>,
        pwm_pins: (
            impl OutputPin + 'static,
            impl OutputPin + 'static,
            impl OutputPin + 'static,
        ),
        initial_duty_pct: u8,
    ) -> Result<Self, FanError> {
        let mut ledc = Ledc::new(ledc);
        ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);

        // 80 MHz APB / 25 kHz = 3 200 counts, so 10 bits of resolution fit.
        let timer = LEDC_TIMER.init(ledc.timer::<LowSpeed>(timer::Number::Timer0));
        timer.configure(timer::config::Config {
            duty: timer::config::Duty::Duty10Bit,
            clock_source: timer::LSClockSource::APBClk,
            frequency: Rate::from_hz(FAN_PWM_FREQ_HZ),
        })?;
        let timer: &'static Timer<'static, LowSpeed> = timer;

        let gate_duty = gate_duty_pct(initial_duty_pct);
        let mut channels = [
            ledc.channel(channel::Number::Channel0, pwm_pins.0),
            ledc.channel(channel::Number::Channel1, pwm_pins.1),
            ledc.channel(channel::Number::Channel2, pwm_pins.2),
        ];
        for ch in channels.iter_mut() {
            ch.configure(channel::config::Config {
                timer,
                duty_pct: gate_duty,
                drive_mode: DriveMode::PushPull,
            })?;
        }

        Ok(Self { channels })
    }

    /// Sets the duty seen by fan `index` (0-based), in percent.
    pub fn set_duty(&self, index: usize, duty_pct: u8) -> Result<(), FanError> {
        self.channels[index].set_duty(gate_duty_pct(duty_pct))?;
        Ok(())
    }

    /// Sets the same duty on every fan.
    pub fn set_all(&self, duty_pct: u8) -> Result<(), FanError> {
        for index in 0..FAN_COUNT {
            self.set_duty(index, duty_pct)?;
        }
        Ok(())
    }
}

/// The N-MOSFET inverts the signal: fan duty -> gate duty.
fn gate_duty_pct(fan_duty_pct: u8) -> u8 {
    100 - fan_duty_pct.min(100)
}

/// Creates the input for a tachometer pin. The board has a 10k pull-up to
/// 3.3 V and an RC filter, so the internal pull is left off.
pub fn tach_input(pin: impl InputPin + 'static) -> Input<'static> {
    Input::new(pin, InputConfig::default().with_pull(Pull::None))
}

/// Counts falling edges on the tachometer of fan `index` forever.
#[embassy_executor::task(pool_size = FAN_COUNT)]
pub async fn tach_task(index: usize, mut input: Input<'static>) {
    loop {
        input.wait_for_falling_edge().await;
        TACH_PULSES[index].fetch_add(1, Ordering::Relaxed);
    }
}

/// Turns pulse counts into RPM between two calls of [`RpmMeter::sample`].
pub struct RpmMeter {
    last_counts: [u32; FAN_COUNT],
    last_time: Instant,
}

impl RpmMeter {
    pub fn new() -> Self {
        Self {
            last_counts: core::array::from_fn(|i| TACH_PULSES[i].load(Ordering::Relaxed)),
            last_time: Instant::now(),
        }
    }

    /// RPM of each fan since the previous sample.
    pub fn sample(&mut self) -> [u32; FAN_COUNT] {
        let now = Instant::now();
        let elapsed_ms = (now - self.last_time).as_millis().max(1);
        self.last_time = now;

        core::array::from_fn(|i| {
            let count = TACH_PULSES[i].load(Ordering::Relaxed);
            let pulses = count.wrapping_sub(self.last_counts[i]) as u64;
            self.last_counts[i] = count;
            (pulses * 60_000 / (elapsed_ms * FAN_TACH_PULSES_PER_REV as u64)) as u32
        })
    }
}

impl Default for RpmMeter {
    fn default() -> Self {
        Self::new()
    }
}
