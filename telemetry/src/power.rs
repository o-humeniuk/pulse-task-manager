//! Windows maximum processor state of the active power plan. Windows keeps
//! the value, so a change outlasts Pulse.
use super::*;
use windows_sys::{Win32::System::Power::*, core::GUID};

/// Values the Settings page offers. Lower ones can leave a machine barely usable.
pub const PRESETS: [u32; 7] = [50, 60, 70, 80, 90, 99, 100];
const RANGE: std::ops::RangeInclusive<u32> = 50..=100;
const PROCESSOR: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);
const MAXIMUM: GUID = GUID::from_u128(0xbc5038f7_23e0_4960_96da_33abaf5935ec);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Ac,
    Dc,
}
impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Ac => "when plugged in",
            Source::Dc => "on battery",
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub plan: String,
    pub ac: u32,
    pub dc: u32,
}

/// The active scheme identifier, released when dropped.
struct Scheme(*mut GUID);
impl Scheme {
    fn active() -> Result<Self, String> {
        let mut guid = null_mut();
        check(unsafe { PowerGetActiveScheme(null_mut(), &mut guid) })?;
        if guid.is_null() {
            return Err("No active power plan".into());
        }
        Ok(Self(guid))
    }
    fn name(&self) -> Option<String> {
        let mut bytes = 0;
        unsafe {
            PowerReadFriendlyName(null_mut(), self.0, null(), null(), null_mut(), &mut bytes);
            let mut buffer = vec![0u16; (bytes as usize).div_ceil(2)];
            if buffer.is_empty()
                || PowerReadFriendlyName(
                    null_mut(),
                    self.0,
                    null(),
                    null(),
                    buffer.as_mut_ptr().cast(),
                    &mut bytes,
                ) != 0
            {
                return None;
            }
            Some(string(&buffer)).filter(|s| !s.is_empty())
        }
    }
}
impl Drop for Scheme {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0.cast());
        }
    }
}
fn check(code: u32) -> Result<(), String> {
    if code == 0 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(code as i32).to_string())
    }
}
pub fn read() -> Result<Limits, String> {
    let scheme = Scheme::active()?;
    let (mut ac, mut dc) = (0, 0);
    unsafe {
        check(PowerReadACValueIndex(
            null_mut(),
            scheme.0,
            &PROCESSOR,
            &MAXIMUM,
            &mut ac,
        ))?;
        check(PowerReadDCValueIndex(
            null_mut(),
            scheme.0,
            &PROCESSOR,
            &MAXIMUM,
            &mut dc,
        ))?;
    }
    Ok(Limits {
        plan: scheme.name().unwrap_or_else(|| "Active".into()),
        ac,
        dc,
    })
}
/// Writes the limit to the active plan and applies it. Never elevates.
pub fn set(source: Source, percent: u32) -> Result<(), String> {
    if !RANGE.contains(&percent) {
        return Err("CPU limit must be 50 to 100%".into());
    }
    let scheme = Scheme::active()?;
    unsafe {
        check(match source {
            Source::Ac => {
                PowerWriteACValueIndex(null_mut(), scheme.0, &PROCESSOR, &MAXIMUM, percent)
            }
            Source::Dc => {
                PowerWriteDCValueIndex(null_mut(), scheme.0, &PROCESSOR, &MAXIMUM, percent)
            }
        })?;
        // A written value takes effect only when its plan is activated again.
        check(PowerSetActiveScheme(null_mut(), scheme.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_values_outside_the_offered_range() {
        for v in [0, 49, 101, u32::MAX] {
            assert_eq!(
                set(Source::Ac, v),
                Err("CPU limit must be 50 to 100%".into())
            );
            assert_eq!(
                set(Source::Dc, v),
                Err("CPU limit must be 50 to 100%".into())
            );
        }
    }

    #[test]
    fn presets_stay_inside_the_accepted_range() {
        assert!(PRESETS.iter().all(|v| RANGE.contains(v)));
    }

    #[test]
    fn reads_percentages_when_available() {
        // Hosted runners may expose no power scheme. Only check what was read.
        if let Ok(l) = read() {
            assert!(l.ac <= 100 && l.dc <= 100);
        }
    }
}
