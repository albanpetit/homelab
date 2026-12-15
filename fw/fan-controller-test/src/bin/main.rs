//! Fan controller bring-up test: 12 V over USB PD, 3 fans at the test duty, LEDs in
//! static blue, RPM and VBUS reported on the USB Serial/JTAG console.

#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use embassy_executor::Spawner;
use embassy_time::{Duration, Instant, Timer};
use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    i2c::master::{Config as I2cConfig, I2c},
    time::Rate,
    timer::timg::TimerGroup,
};
use fan_controller_test::{
    board::Board,
    config,
    fans::{Fans, RpmMeter, tach_input, tach_task},
    leds::{LedStrip, RgbLine},
    pd::Ap33772s,
};
use log::{error, info, warn};

// Application descriptor required by the ESP-IDF second-stage bootloader.
esp_bootloader_esp_idf::esp_app_desc!();

#[allow(
    clippy::large_stack_frames,
    reason = "main owns the drivers, including the LED frame buffer"
)]
#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    esp_println::logger::init_logger_from_env();

    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    let board = Board::new(peripherals);

    // 1. Before anything else: keep the WS2812B line low while 5 V is absent.
    let rgb_line = RgbLine::hold_low(board.rgb_data, board.rgb_spi, board.rgb_dma);

    let timg0 = TimerGroup::new(board.timg0);
    esp_rtos::start(timg0.timer0, board.cpu_int0);
    info!("fan-controller-test {}", env!("CARGO_PKG_VERSION"));

    // 2. Fan PWM at the test duty. The fans only spin once 12 V is up.
    let fans = Fans::new(
        board.ledc,
        (board.fan1.pwm, board.fan2.pwm, board.fan3.pwm),
        config::FAN_DUTY_PCT,
    )
    .expect("LEDC configuration");
    info!(
        "Fans: PWM {} Hz, duty {} %",
        config::FAN_PWM_FREQ_HZ,
        config::FAN_DUTY_PCT
    );

    spawner.spawn(tach_task(0, tach_input(board.fan1.tach)).expect("tach task 1"));
    spawner.spawn(tach_task(1, tach_input(board.fan2.tach)).expect("tach task 2"));
    spawner.spawn(tach_task(2, tach_input(board.fan3.tach)).expect("tach task 3"));

    // 3. Ask the AP33772S for 12 V, retrying until the source provides it.
    let i2c = I2c::new(
        board.i2c,
        I2cConfig::default().with_frequency(Rate::from_khz(100)),
    )
    .expect("I2C configuration")
    .with_sda(board.sda)
    .with_scl(board.scl)
    .into_async();
    let mut pd = Ap33772s::new(i2c);

    loop {
        match pd
            .negotiate_fixed(
                config::PD_TARGET_MV,
                config::PD_MAX_CURRENT_MA,
                config::PD_VOUT_OK_MV,
                Duration::from_millis(config::PD_READY_TIMEOUT_MS),
                Duration::from_millis(config::PD_VOUT_TIMEOUT_MS),
            )
            .await
        {
            Ok(pdo) => {
                info!("PD: {} mV contract on PDO{}", pdo.voltage_mv, pdo.index);
                break;
            }
            Err(e) => {
                error!(
                    "PD: negotiation failed: {e:?}, retry in {} ms",
                    config::PD_RETRY_DELAY_MS
                );
                Timer::after_millis(config::PD_RETRY_DELAY_MS).await;
            }
        }
    }

    // 4. 12 V is up, so the 5 V buck starts: let it and the fans settle,
    //    then light the LEDs.
    Timer::after_millis(config::LED_START_DELAY_MS).await;
    let mut leds = rgb_line.enable().expect("LED SPI configuration");
    show_leds(&mut leds);
    info!(
        "LEDs: {} per fan, colours {:?} at {}/255",
        config::LEDS_PER_FAN,
        config::FAN_LED_COLORS,
        config::LED_BRIGHTNESS
    );

    // 5. Refresh the LEDs and report RPM and VBUS.
    let mut rpm = RpmMeter::new();
    let mut next_report = Instant::now() + Duration::from_millis(config::REPORT_PERIOD_MS);
    loop {
        if config::LED_REFRESH_MS > 0 {
            Timer::after_millis(config::LED_REFRESH_MS.min(config::REPORT_PERIOD_MS)).await;
            show_leds(&mut leds);
        } else {
            Timer::at(next_report).await;
        }
        if Instant::now() < next_report {
            continue;
        }
        next_report += Duration::from_millis(config::REPORT_PERIOD_MS);

        let [rpm1, rpm2, rpm3] = rpm.sample();
        match pd.measure().await {
            Ok(m) => info!(
                "RPM {rpm1:>4} {rpm2:>4} {rpm3:>4} | VBUS {} mV {} mA {} C",
                m.voltage_mv, m.current_ma, m.temperature_c
            ),
            Err(e) => warn!("RPM {rpm1:>4} {rpm2:>4} {rpm3:>4} | AP33772S read failed: {e:?}"),
        }
        if let Ok(Some(faults)) = pd.faults().await {
            warn!("PD protection: {faults:?}");
        }

        // Keep the fans at the test duty (no-op unless something changed it).
        if let Err(e) = fans.set_all(config::FAN_DUTY_PCT) {
            error!("Fans: {e:?}");
        }
    }
}

/// Sends the test colours to the whole chain.
fn show_leds(leds: &mut LedStrip) {
    if let Err(e) = leds.fill_per_fan(config::FAN_LED_COLORS, config::LED_BRIGHTNESS) {
        error!("LEDs: {e:?}");
    }
}
