//! AP33772S USB PD 3.1 sink controller, driven over I2C.
//!
//! The AP33772S negotiates 5 V on its own. Any other voltage has to be asked
//! for by the MCU: read the source capabilities (PDOs), pick the fixed 12 V
//! PDO and write a request (RDO) to `PD_REQMSG`.
//!
//! Register map and field encodings: AP33772S datasheet (Diodes DS46176) and
//! the CentyLab reference library (`CentyLab/AP33772S-CentyLab`). Multi-byte
//! registers are little-endian.
//!
//! On this board the bus goes through a PCA9306 level translator (3.3 V on the
//! ESP32 side, 5 V on the AP33772S side), so it stays at 100 kHz.

use embassy_time::{Duration, Instant, Timer};
use esp_hal::{
    Async,
    i2c::master::{Error as I2cError, I2c},
};
use log::{debug, info};

/// 7-bit I2C address of the AP33772S.
pub const ADDRESS: u8 = 0x52;

/// Register addresses.
mod reg {
    /// STARTED / READY / NEWPDO / UVP / OVP / OCP / OTP, cleared on read.
    pub const STATUS: u8 = 0x01;
    /// VOUT voltage, 16 bits, 80 mV/LSB.
    pub const VOLTAGE: u8 = 0x11;
    /// VOUT current, 8 bits, 24 mA/LSB.
    pub const CURRENT: u8 = 0x12;
    /// Temperature, 8 bits, degrees Celsius.
    pub const TEMP: u8 = 0x13;
    /// Voltage of the last accepted request, 16 bits, 50 mV/LSB.
    pub const VREQ: u8 = 0x14;
    /// All source PDOs: 13 x 16 bits (7 SPR then 6 EPR).
    pub const SRCPDO: u8 = 0x20;
    /// Request message: PDO index, current and voltage selection.
    pub const PD_REQMSG: u8 = 0x31;
    /// Result of the last request.
    pub const PD_MSGRLT: u8 = 0x33;
}

/// STATUS register bits.
#[allow(dead_code, reason = "documents the whole register")]
mod status {
    pub const STARTED: u8 = 1 << 0;
    pub const READY: u8 = 1 << 1;
    pub const NEWPDO: u8 = 1 << 2;
    pub const UVP: u8 = 1 << 3;
    pub const OVP: u8 = 1 << 4;
    pub const OCP: u8 = 1 << 5;
    pub const OTP: u8 = 1 << 6;
}

/// PD_MSGRLT bit set when the source accepted the request.
const MSGRLT_SUCCESS: u8 = 1 << 0;

/// Number of PDO slots (SPR 1-7, EPR 8-13).
pub const PDO_COUNT: usize = 13;
/// Slots 1-7 are SPR (100 mV/LSB), 8-13 are EPR (200 mV/LSB).
const SPR_PDO_COUNT: usize = 7;

/// Encoded current field shared by the PDOs and the request:
/// 0 = below 1.25 A, then one step per 0.25 A, 15 = 5 A and above.
fn current_code(ma: u32) -> u8 {
    if ma < 1_250 {
        0
    } else {
        (((ma - 1_250) / 250) + 1).min(15) as u8
    }
}

/// Lower bound of an encoded current range, in mA.
fn current_from_code(code: u8) -> u32 {
    if code == 0 {
        1_000
    } else {
        1_250 + (code as u32 - 1) * 250
    }
}

/// Kind of power supply described by a PDO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdoKind {
    /// Fixed voltage.
    Fixed,
    /// Programmable (PPS in SPR, AVS in EPR).
    Adjustable,
}

/// One source capability, decoded from the 16-bit SRCPDO entry.
#[derive(Debug, Clone, Copy)]
pub struct Pdo {
    /// 1-based index, as expected by `PD_REQMSG`.
    pub index: u8,
    pub kind: PdoKind,
    /// Maximum voltage in mV.
    pub voltage_mv: u32,
    /// Encoded maximum current (see [`current_code`]).
    pub current_code: u8,
}

impl Pdo {
    fn decode(index: u8, raw: u16) -> Option<Self> {
        let detected = raw & (1 << 15) != 0;
        if !detected {
            return None;
        }
        let unit_mv = if (index as usize) <= SPR_PDO_COUNT {
            100
        } else {
            200
        };
        Some(Self {
            index,
            kind: if raw & (1 << 14) == 0 {
                PdoKind::Fixed
            } else {
                PdoKind::Adjustable
            },
            voltage_mv: (raw & 0xFF) as u32 * unit_mv,
            current_code: ((raw >> 10) & 0x0F) as u8,
        })
    }

    /// Lower bound of the maximum current offered, in mA.
    pub fn max_current_ma(&self) -> u32 {
        current_from_code(self.current_code)
    }
}

/// Snapshot of the output measured by the AP33772S.
#[derive(Debug, Clone, Copy)]
pub struct Measurements {
    pub voltage_mv: u32,
    pub current_ma: u32,
    pub temperature_c: u8,
}

/// Why the negotiation failed.
#[derive(Debug)]
pub enum PdError {
    /// I2C transfer failed (chip not powered, bus stuck low, translator off).
    I2c(I2cError),
    /// The AP33772S did not report READY in time.
    NotReady,
    /// The source does not offer the requested fixed voltage.
    NoMatchingPdo { target_mv: u32 },
    /// The source rejected the request (raw PD_MSGRLT value).
    Rejected(u8),
    /// The request was accepted but VOUT did not reach the threshold.
    VoutTimeout { measured_mv: u32 },
}

impl From<I2cError> for PdError {
    fn from(e: I2cError) -> Self {
        Self::I2c(e)
    }
}

/// AP33772S driver.
pub struct Ap33772s {
    i2c: I2c<'static, Async>,
}

impl Ap33772s {
    pub fn new(i2c: I2c<'static, Async>) -> Self {
        Self { i2c }
    }

    async fn read<const N: usize>(&mut self, register: u8) -> Result<[u8; N], I2cError> {
        let mut buf = [0u8; N];
        self.i2c
            .write_read_async(ADDRESS, &[register], &mut buf)
            .await?;
        Ok(buf)
    }

    async fn read_u8(&mut self, register: u8) -> Result<u8, I2cError> {
        Ok(self.read::<1>(register).await?[0])
    }

    async fn read_u16(&mut self, register: u8) -> Result<u16, I2cError> {
        Ok(u16::from_le_bytes(self.read::<2>(register).await?))
    }

    /// Waits until the chip reports READY. STATUS is cleared on read, so the
    /// bits seen on successive reads are accumulated.
    pub async fn wait_ready(&mut self, timeout: Duration) -> Result<(), PdError> {
        let deadline = Instant::now() + timeout;
        let mut seen = 0u8;
        loop {
            match self.read_u8(reg::STATUS).await {
                Ok(s) => {
                    seen |= s;
                    if seen & status::READY != 0 {
                        debug!("AP33772S STATUS = {seen:#010b}");
                        return Ok(());
                    }
                }
                // The chip may still be booting: keep polling until the deadline.
                Err(e) if Instant::now() >= deadline => return Err(e.into()),
                Err(_) => {}
            }
            if Instant::now() >= deadline {
                return Err(PdError::NotReady);
            }
            Timer::after_millis(50).await;
        }
    }

    /// Reads and decodes the source capabilities.
    pub async fn source_pdos(&mut self) -> Result<[Option<Pdo>; PDO_COUNT], PdError> {
        let raw = self.read::<{ PDO_COUNT * 2 }>(reg::SRCPDO).await?;
        let mut pdos = [None; PDO_COUNT];
        for (i, slot) in pdos.iter_mut().enumerate() {
            let word = u16::from_le_bytes([raw[2 * i], raw[2 * i + 1]]);
            *slot = Pdo::decode(i as u8 + 1, word);
        }
        Ok(pdos)
    }

    /// Sends a request for a fixed PDO and returns the PD_MSGRLT value.
    async fn request_fixed(&mut self, pdo: &Pdo, max_current_ma: u32) -> Result<u8, PdError> {
        let current_sel = pdo.current_code.min(current_code(max_current_ma));
        // [15:12] PDO_INDEX, [11:8] CURRENT_SEL, [7:0] VOLTAGE_SEL (unused for fixed PDOs).
        let rdo: u16 = ((pdo.index as u16) << 12) | ((current_sel as u16) << 8);
        let [lo, hi] = rdo.to_le_bytes();
        self.i2c
            .write_async(ADDRESS, &[reg::PD_REQMSG, lo, hi])
            .await?;

        // The PD exchange takes a few tens of ms; MSGRLT reads 0 while busy.
        let deadline = Instant::now() + Duration::from_millis(1_000);
        loop {
            Timer::after_millis(20).await;
            let result = self.read_u8(reg::PD_MSGRLT).await?;
            if result != 0 || Instant::now() >= deadline {
                return Ok(result);
            }
        }
    }

    /// Full sequence: wait for the chip, find the fixed PDO at `target_mv`,
    /// request it and wait until VOUT is above `vout_ok_mv`.
    pub async fn negotiate_fixed(
        &mut self,
        target_mv: u32,
        max_current_ma: u32,
        vout_ok_mv: u32,
        ready_timeout: Duration,
        vout_timeout: Duration,
    ) -> Result<Pdo, PdError> {
        self.wait_ready(ready_timeout).await?;

        let pdos = self.source_pdos().await?;
        for pdo in pdos.iter().flatten() {
            info!(
                "PD source PDO{}: {:?} {} mV, max {} mA",
                pdo.index,
                pdo.kind,
                pdo.voltage_mv,
                pdo.max_current_ma()
            );
        }

        let pdo = pdos
            .iter()
            .flatten()
            .find(|p| p.kind == PdoKind::Fixed && p.voltage_mv == target_mv)
            .copied()
            .ok_or(PdError::NoMatchingPdo { target_mv })?;

        info!("PD requesting PDO{} ({} mV)", pdo.index, pdo.voltage_mv);
        let result = self.request_fixed(&pdo, max_current_ma).await?;
        if result & MSGRLT_SUCCESS == 0 {
            return Err(PdError::Rejected(result));
        }

        let deadline = Instant::now() + vout_timeout;
        loop {
            let m = self.measure().await?;
            if m.voltage_mv >= vout_ok_mv {
                info!("PD VOUT = {} mV", m.voltage_mv);
                return Ok(pdo);
            }
            if Instant::now() >= deadline {
                return Err(PdError::VoutTimeout {
                    measured_mv: m.voltage_mv,
                });
            }
            Timer::after_millis(20).await;
        }
    }

    /// Reads VOUT voltage, current and temperature.
    pub async fn measure(&mut self) -> Result<Measurements, I2cError> {
        Ok(Measurements {
            voltage_mv: self.read_u16(reg::VOLTAGE).await? as u32 * 80,
            current_ma: self.read_u8(reg::CURRENT).await? as u32 * 24,
            temperature_c: self.read_u8(reg::TEMP).await?,
        })
    }

    /// Voltage of the last accepted request, in mV.
    pub async fn requested_voltage_mv(&mut self) -> Result<u32, I2cError> {
        Ok(self.read_u16(reg::VREQ).await? as u32 * 50)
    }

    /// Protection flags (UVP/OVP/OCP/OTP) raised since the last read, if any.
    pub async fn faults(&mut self) -> Result<Option<Faults>, I2cError> {
        let s = self.read_u8(reg::STATUS).await?;
        let f = Faults {
            under_voltage: s & status::UVP != 0,
            over_voltage: s & status::OVP != 0,
            over_current: s & status::OCP != 0,
            over_temperature: s & status::OTP != 0,
        };
        if s & status::NEWPDO != 0 {
            debug!("AP33772S reports new source PDOs");
        }
        Ok(f.any().then_some(f))
    }
}

/// Protection flags from the STATUS register.
#[derive(Debug, Clone, Copy)]
pub struct Faults {
    pub under_voltage: bool,
    pub over_voltage: bool,
    pub over_current: bool,
    pub over_temperature: bool,
}

impl Faults {
    fn any(&self) -> bool {
        self.under_voltage || self.over_voltage || self.over_current || self.over_temperature
    }
}
