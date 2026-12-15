# fan-controller-test

Bring-up test firmware for the fan controller PCB (`ecad/fan-controller/`,
v1.2.0), written in Rust.

What it does, in this order:

1. Holds the WS2812B data line (IO20) low, so the AHCT125 buffer cannot
   back-feed the 5 V rail while it is off.
2. Starts the three fan PWM outputs at 25 kHz, at the duty set in
   `config.rs` (`FAN_DUTY_PCT`, 100 %).
3. Asks the AP33772S for 12 V over I2C and waits until VOUT is above 11 V.
   On failure it logs the reason and retries every 5 s.
4. Lights the 48 LEDs in static blue 1 s after 12 V is up (5 V soft-start
   and fan spin-up), colour per fan in `FAN_LED_COLORS`, then re-sends the
   frame every second (`LED_REFRESH_MS`, 0 to disable).
5. Every 2 s, logs the RPM of each fan and the VBUS voltage, current and
   temperature measured by the AP33772S.

## Stack

Bare-metal `no_std` with [esp-hal](https://github.com/esp-rs/esp-hal) 1.2 and
the Embassy async executor (on `esp-rtos`), generated with `esp-generate`.
No ESP-IDF install is needed: the ESP32-C3 is RISC-V, so the stable Rust
toolchain is enough. The test has no Wi-Fi; `esp-radio` can be added later for
the UDP telemetry.

## Layout

| File               | Role                                                                  |
| ------------------ | --------------------------------------------------------------------- |
| `src/bin/main.rs`  | Start-up sequence and report loop                                     |
| `src/board.rs`     | Pin map, checked against the nets of `fan-controller.kicad_pcb`       |
| `src/config.rs`    | Test values: fan duty, LED colour and brightness, PD voltage, timeouts |
| `src/pd.rs`        | AP33772S driver: source PDOs, 12 V request, measurements, faults      |
| `src/fans.rs`      | LEDC PWM (inverted by the 2N7002), tachometer tasks, RPM              |
| `src/leds.rs`      | IO20 hold-low, then WS2812B chain driven by SPI2 + DMA                |

## Pin map

| Signal    | GPIO      | Notes                                         |
| --------- | --------- | --------------------------------------------- |
| FAN1 PWM  | IO0       | Through Q3 2N7002: GPIO high = fan input low  |
| FAN1 TACH | IO1       | 10k pull-up to 3.3 V, 1k + 1 nF filter        |
| FAN2 PWM  | IO10      | Q4                                            |
| FAN2 TACH | IO4       |                                               |
| FAN3 PWM  | IO5       | Q5                                            |
| FAN3 TACH | IO6       |                                               |
| I2C SDA   | IO7       | PCA9306 to AP33772S (0x52), 100 kHz           |
| I2C SCL   | IO8       |                                               |
| RGB data  | IO20      | AHCT125 gate 1, chain J2 -> J4 -> J6          |
| USB       | IO18/IO19 | USB Serial/JTAG: flashing and console         |

## Build and flash

One-time setup:

```sh
rustup target add riscv32imc-unknown-none-elf
rustup component add rust-src
cargo install espflash --locked
```

Connect the board over USB-C (data path of the PD/data splitter), then:

```sh
cd fw/fan-controller-test
cargo run --release      # build, flash and open the console
```

If the port does not show up, hold BOOT (IO9) while pressing RESET.
The log level is set in `.cargo/esp-config.toml` (`ESP_LOG`, `debug` shows
the raw AP33772S status).

## Expected console output

```
INFO - PD source PDO1: Fixed 5000 mV, max 3000 mA
INFO - PD source PDO2: Fixed 9000 mV, max 3000 mA
INFO - PD source PDO3: Fixed 12000 mV, max 3000 mA
INFO - PD requesting PDO3 (12000 mV)
INFO - PD VOUT = 12080 mV
INFO - LEDs: 48 x RGB { r: 0, g: 0, b: 255 } at 128/255
INFO - RPM  780  790  775 | VBUS 12080 mV 312 mA 31 C
```

Typical failures:

- `I2c(...)` or `NotReady`: the AP33772S does not answer (chip, PCA9306, pull-ups).
- `NoMatchingPdo`: the charger does not offer 12 V fixed (all PDOs are logged above).
- `VoutTimeout`: the request was accepted but VOUT stayed low (power switch Q1/Q2).
- RPM at 0 with the fan spinning: check the tachometer wire and its pull-up.

The AP33772S register encodings come from the Diodes datasheet (DS46176) as
used by the CentyLab reference library; check them against the datasheet if
the request is rejected.
