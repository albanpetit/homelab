//! Test parameters. Change these values, not the drivers.

use smart_leds::RGB8;

// ---------------------------------------------------------------------------
// Fans (3x Corsair LL120, 4-pin PWM)
// ---------------------------------------------------------------------------

/// Fan speed requested by the test, in percent of the PWM duty seen by the fan.
pub const FAN_DUTY_PCT: u8 = 100;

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

/// Colour of the test.
pub const BLUE: RGB8 = RGB8 { r: 0, g: 0, b: 255 };

/// Static colour of each fan ring (fan 1, fan 2, fan 3).
/// To diagnose the chain, give each fan its own colour, e.g.
/// `[RGB8 { r: 255, g: 0, b: 0 }, RGB8 { r: 0, g: 255, b: 0 }, BLUE]`:
/// a ring showing another fan's colour or a mix points to a bit shift.
pub const FAN_LED_COLORS: [RGB8; FAN_COUNT] = [BLUE; FAN_COUNT];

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

/// Delay between the 12 V contract and the first LED frame. At plug-in the
/// fans spin up and the LEDs power on at the same time; waiting lets the 5 V
/// rail and the LED controllers settle before they receive data.
pub const LED_START_DELAY_MS: u64 = 1_000;

/// The LED frame is sent again at this period, so a frame lost during a
/// supply dip is corrected within one period. 0 disables the refresh.
pub const LED_REFRESH_MS: u64 = 1_000;

// ---------------------------------------------------------------------------
// Monitoring
// ---------------------------------------------------------------------------

/// Period of the RPM / VBUS report on the serial console.
pub const REPORT_PERIOD_MS: u64 = 2_000;
