//! Pin map of the fan controller PCB v1.2.0.
//!
//! Checked against the nets of `ecad/fan-controller/fan-controller.kicad_pcb`
//! (U5 = ESP32-C3-MINI-1U):
//!
//! | Signal     | GPIO | Hardware                                                         |
//! | ---------- | ---- | ---------------------------------------------------------------- |
//! | FAN1-PWM   | IO0  | R23 100R -> Q3 2N7002 gate (R24 10k pull-down) -> J3 pin 4       |
//! | FAN1-TACH  | IO1  | J3 pin 3, R25 10k pull-up to 3V3, R27 1k + C31 1nF filter        |
//! | FAN2-PWM   | IO10 | R30 -> Q4 -> J5 pin 4                                            |
//! | FAN2-TACH  | IO4  | J5 pin 3, R32 pull-up, R33 + C36 filter                          |
//! | FAN3-PWM   | IO5  | R34 -> Q5 -> J7 pin 4                                            |
//! | FAN3-TACH  | IO6  | J7 pin 3, R36 pull-up, R37 + C39 filter                          |
//! | SDA        | IO7  | R18 2.2k to 3V3, PCA9306 U3 -> AP33772S U4 (0x52)                |
//! | SCL        | IO8  | R17 2.2k to 3V3, PCA9306 U3 -> AP33772S U4                       |
//! | RGB data   | IO20 | SN74AHCT125 U7 gate 1 -> R26 47R -> J2 pin 2 (then J4, J6)       |
//! | USB D-/D+  | IO18/IO19 | J1 (USB Serial/JTAG console)                               |
//!
//! The PWM outputs drive an N-MOSFET that pulls the fan PWM wire low, so the
//! signal is inverted: GPIO high = fan input low. [`crate::fans`] handles it.

use esp_hal::peripherals::{
    DMA_CH0, FROM_CPU_INTR0, GPIO0, GPIO1, GPIO4, GPIO5, GPIO6, GPIO7, GPIO8, GPIO10, GPIO20, I2C0,
    LEDC, Peripherals, SPI2, TIMG0,
};

/// PWM gate and tachometer input of one fan connector.
pub struct FanPins<Pwm, Tach> {
    pub pwm: Pwm,
    pub tach: Tach,
}

/// Board resources, split out of [`Peripherals`] once at start-up.
pub struct Board {
    /// Timer group and software interrupt used by the esp-rtos scheduler.
    pub timg0: TIMG0<'static>,
    pub cpu_int0: FROM_CPU_INTR0<'static>,

    pub fan1: FanPins<GPIO0<'static>, GPIO1<'static>>,
    pub fan2: FanPins<GPIO10<'static>, GPIO4<'static>>,
    pub fan3: FanPins<GPIO5<'static>, GPIO6<'static>>,
    pub ledc: LEDC<'static>,

    pub i2c: I2C0<'static>,
    pub sda: GPIO7<'static>,
    pub scl: GPIO8<'static>,

    pub rgb_data: GPIO20<'static>,
    /// SPI2 + DMA generate the WS2812B waveform (MOSI on IO20).
    pub rgb_spi: SPI2<'static>,
    pub rgb_dma: DMA_CH0<'static>,
}

impl Board {
    /// Takes the peripherals used by the firmware.
    pub fn new(p: Peripherals) -> Self {
        Self {
            timg0: p.TIMG0,
            cpu_int0: p.FROM_CPU_INTR0,
            fan1: FanPins {
                pwm: p.GPIO0,
                tach: p.GPIO1,
            },
            fan2: FanPins {
                pwm: p.GPIO10,
                tach: p.GPIO4,
            },
            fan3: FanPins {
                pwm: p.GPIO5,
                tach: p.GPIO6,
            },
            ledc: p.LEDC,
            i2c: p.I2C0,
            sda: p.GPIO7,
            scl: p.GPIO8,
            rgb_data: p.GPIO20,
            rgb_spi: p.SPI2,
            rgb_dma: p.DMA_CH0,
        }
    }
}
