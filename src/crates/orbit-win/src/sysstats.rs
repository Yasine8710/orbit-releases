//! Processor and memory load for the bar's meters.
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

/// Idle, kernel and user time in 100 ns units. Kernel time includes idle time.
type Times = (u64, u64, u64);

fn ticks(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

fn times() -> Option<Times> {
    let (mut i, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: writes into three local FILETIMEs.
    unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)) }.ok()?;
    Some((ticks(i), ticks(k), ticks(u)))
}

/// Busy share of the time between two samples, 0 to 100. No elapsed time gives 0.
pub fn cpu_percent(prev: Times, cur: Times) -> u32 {
    let idle = cur.0.saturating_sub(prev.0);
    let total = cur.1.saturating_sub(prev.1) + cur.2.saturating_sub(prev.2);
    if total == 0 {
        return 0;
    }
    (total.saturating_sub(idle) * 100 / total).min(100) as u32
}

/// Remembers the last sample so each call reports the load since the previous one.
#[derive(Default)]
pub struct CpuSampler {
    last: Option<Times>,
}

impl CpuSampler {
    pub fn percent(&mut self) -> u32 {
        let Some(now) = times() else { return 0 };
        let p = self.last.map(|l| cpu_percent(l, now)).unwrap_or(0);
        self.last = Some(now);
        p
    }
}

/// Share of physical memory in use, 0 to 100.
pub fn ram_percent() -> u32 {
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: writes into a local MEMORYSTATUSEX with its length set.
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
        m.dwMemoryLoad.min(100)
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_is_the_busy_share() {
        // 1000 total ticks (kernel 700 incl. 400 idle, user 300), 400 idle: 60 % busy.
        assert_eq!(cpu_percent((0, 0, 0), (400, 700, 300)), 60);
    }

    #[test]
    fn cpu_idle_and_busy_extremes() {
        assert_eq!(cpu_percent((0, 0, 0), (500, 500, 0)), 0);
        assert_eq!(cpu_percent((0, 0, 0), (0, 500, 500)), 100);
    }

    #[test]
    fn cpu_with_no_elapsed_time_is_zero() {
        assert_eq!(cpu_percent((5, 5, 5), (5, 5, 5)), 0);
    }

    #[test]
    fn cpu_never_goes_negative_on_a_counter_glitch() {
        assert_eq!(cpu_percent((100, 100, 100), (50, 50, 50)), 0);
    }

    #[test]
    fn ram_is_a_percentage() {
        assert!(ram_percent() <= 100);
    }
}
