//! Test parameters. Change these values, not the drivers.

use smart_leds::RGB8;

// ---------------------------------------------------------------------------
// Fans (3x Corsair LL120, 4-pin PWM)
// ---------------------------------------------------------------------------

/// Fan speed requested by the test, in percent of the PWM duty seen by the fan.
pub const FAN_DUTY_PCT: u8 = 50;

/// PWM frequency required by the Intel 4-wire fan specification.
pub const FAN_PWM_FREQ_HZ: u32 = 25_000;

/// Tachometer pulses per revolution (2 for standard PC fans).
pub const FAN_TACH_PULSES_PER_REV: u32 = 2;

// ---------------------------------------------------------------------------
// RGB (one daisy chain of 48 WS2812B: LEDs 0-15 fan 1, 16-31 fan 2, 32-47 fan 3)
// ---------------------------------------------------------------------------

/// LEDs per fan ring.
pub const LEDS_PER_FAN: usize = 16;

/// Number of fans on the chain.
pub const FAN_COUNT: usize = 3;

/// Total number of LEDs on the chain.
pub const LED_COUNT: usize = LEDS_PER_FAN * FAN_COUNT;

/// Static colour shown by the test.
pub const LED_COLOR: RGB8 = RGB8 { r: 0, g: 0, b: 255 };

/// Global brightness, 0-255. 128 keeps the 5 V rail well below its limit
/// (48 LEDs with the blue die only, about 0.5 A).
pub const LED_BRIGHTNESS: u8 = 128;

// ---------------------------------------------------------------------------
// USB Power Delivery (AP33772S)
// ---------------------------------------------------------------------------

/// Voltage requested from the USB PD source.
pub const PD_TARGET_MV: u32 = 12_000;

/// Upper bound of the current requested from the source.
/// 3 x LL120 (about 0.25 A each) + 48 LEDs through the 5 V buck stay well under.
pub const PD_MAX_CURRENT_MA: u32 = 3_000;

/// VOUT must reach this value before the 12 V rail is considered up.
/// The 5 V buck (U2) only starts above about 9 V on VCC.
pub const PD_VOUT_OK_MV: u32 = 11_000;

/// Time allowed for the AP33772S to report READY after power-up.
pub const PD_READY_TIMEOUT_MS: u64 = 3_000;

/// Time allowed for VOUT to reach [`PD_VOUT_OK_MV`] after the request.
pub const PD_VOUT_TIMEOUT_MS: u64 = 3_000;

/// Delay before a new attempt when the negotiation fails.
pub const PD_RETRY_DELAY_MS: u64 = 5_000;

/// Delay given to the 5 V buck soft-start before the first LED frame.
pub const RAIL_5V_SETTLE_MS: u64 = 50;

// ---------------------------------------------------------------------------
// Monitoring
// ---------------------------------------------------------------------------

/// Period of the RPM / VBUS report on the serial console.
pub const REPORT_PERIOD_MS: u64 = 2_000;
