//! Memory is stored in tenths of a GiB so the slider, presets and JVM agree.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize, Serializer};
use std::{fmt, str::FromStr, sync::LazyLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "f64")]
pub struct Memory(u32);

impl Memory {
    pub const MIN: Self = Self(10);

    fn from_bytes(bytes: u64) -> Self {
        // Round down to a selectable amount. Don't use free RAM, which changes
        // while dragging and would make saved settings unstable.
        let tenths = bytes.saturating_mul(10) / (1 << 30);
        Self(tenths.clamp(Self::MIN.0 as u64, u32::MAX as u64) as u32)
    }

    pub fn maximum() -> Self {
        static TOTAL: LazyLock<Memory> = LazyLock::new(|| {
            let info = rustix::system::sysinfo();
            Memory::from_bytes(info.totalram * u64::from(info.mem_unit))
        });
        *TOTAL
    }

    pub fn preset(id: u32) -> Self {
        Self(match id {
            2 => 40,
            3 => 80,
            _ => 60,
        })
        .min(Self::maximum())
    }

    pub fn tenths(self) -> u32 {
        self.0
    }
    pub fn limited(steps: u32) -> Self {
        Self(steps).clamp(Self::MIN, Self::maximum())
    }
    pub fn step(self, delta: i32) -> Self {
        Self::limited(self.0.saturating_add_signed(delta))
    }
    pub fn validate(self) -> Result<()> {
        ensure!(
            (Self::MIN..=Self::maximum()).contains(&self),
            "内存应为 {} 至 {} GB",
            Self::MIN,
            Self::maximum()
        );
        Ok(())
    }

    pub fn mib(self) -> u64 {
        (u64::from(self.0) * 1024 + 5) / 10
    }
}

impl fmt::Display for Memory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.0 / 10, self.0 % 10)
    }
}

impl TryFrom<f64> for Memory {
    type Error = anyhow::Error;
    fn try_from(gib: f64) -> Result<Self> {
        let steps = gib * 10.;
        ensure!(
            (10.0..=u32::MAX as f64).contains(&steps) && (steps.round() - steps).abs() < 1e-7,
            "内存以 0.1 GB 为单位，至少 1.0 GB"
        );
        Ok(Self(steps.round() as u32))
    }
}
impl FromStr for Memory {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        let value = Self::try_from(s.parse::<f64>()?)?;
        value.validate()?;
        Ok(value)
    }
}
impl Serialize for Memory {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.0.is_multiple_of(10) {
            s.serialize_u32(self.0 / 10)
        } else {
            s.serialize_f64(self.0 as f64 / 10.)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_capacity_does_not_round_up() {
        assert_eq!(Memory::from_bytes(16_236_312 * 1024), Memory(154));
        assert_eq!(Memory::from_bytes(64 << 30), Memory(640));
        assert_eq!(Memory::MIN.step(-1), Memory::MIN);
        assert_eq!(Memory::maximum().step(1), Memory::maximum());
        assert!(Memory::maximum().to_string().parse::<Memory>().is_ok());
        assert!(
            format!("{}.0", Memory::maximum().0 / 10 + 1)
                .parse::<Memory>()
                .is_err()
        );
    }
    #[test]
    fn exact_decimal_and_integer_compatibility() -> Result<()> {
        for (json, steps, mib) in [
            ("1", 10, 1024),
            ("2.0", 20, 2048),
            ("2.1", 21, 2150),
            ("4.5", 45, 4608),
            ("10.9", 109, 11162),
        ] {
            let value: Memory = serde_json::from_str(json)?;
            assert_eq!(value.tenths(), steps);
            assert_eq!(value.mib(), mib);
            assert_eq!(
                serde_json::from_str::<Memory>(&serde_json::to_string(&value)?)?,
                value
            )
        }
        assert_eq!(serde_json::to_string(&Memory(60))?, "6");
        for bad in ["0.9", "2.08", "NaN", "-2", "inf"] {
            assert!(bad.parse::<Memory>().is_err())
        }
        Ok(())
    }
}
