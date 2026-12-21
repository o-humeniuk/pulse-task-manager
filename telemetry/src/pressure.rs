//! Local diagnostics. The sampling thread owns its PDH query and its rate history.
use super::*;
use std::cell::RefCell;

#[derive(Clone, Copy, Default, Debug)]
pub struct Pressure {
    pub queue: Option<f64>,
    pub pages: Option<f64>,
    pub commit: Option<f64>,
    pub latency: Option<f64>,
    pub busy: Option<f64>,
    pub handles: Option<f64>,
}

const PATHS: [&str; 5] = [
    r"\System\Processor Queue Length",
    r"\Memory\Pages Input/sec",
    r"\Memory\% Committed Bytes In Use",
    r"\PhysicalDisk(_Total)\Avg. Disk sec/Transfer",
    r"\PhysicalDisk(_Total)\% Idle Time",
];

struct Probe {
    counters: Counters,
    primed: bool,
}

impl Probe {
    fn new() -> Self {
        let mut counters = Counters {
            query: null_mut(),
            handles: Default::default(),
        };
        unsafe {
            let mut query = null_mut();
            if PdhOpenQueryW(null(), 0, &mut query) == 0 {
                counters.query = query;
                for (slot, path) in counters.handles.iter_mut().zip(PATHS) {
                    let mut handle = null_mut();
                    if PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, &mut handle) == 0 {
                        *slot = handle;
                    }
                }
            }
        }
        Self {
            counters,
            primed: false,
        }
    }

    fn sample(&mut self) -> Pressure {
        let query = self.counters.query;
        let collected = !query.is_null() && unsafe { PdhCollectQueryData(query) } == 0;
        let ready = std::mem::replace(&mut self.primed, collected);
        let mut pressure = if collected {
            convert(
                std::array::from_fn(|i| value(self.counters.handles[i])),
                ready,
            )
        } else {
            Pressure::default()
        };
        // The performance snapshot reports system-wide handles independently
        // of PDH availability or whether a second sample is present.
        let mut info = PERFORMANCE_INFORMATION::default();
        if unsafe { K32GetPerformanceInfo(&mut info, size_of::<PERFORMANCE_INFORMATION>() as u32) }
            != 0
        {
            pressure.handles = Some(f64::from(info.HandleCount));
        }
        pressure
    }
}

fn value(h: PDH_HCOUNTER) -> Option<f64> {
    let mut raw = PDH_FMT_COUNTERVALUE::default();
    if h.is_null()
        || unsafe { PdhGetFormattedCounterValue(h, PDH_FMT_DOUBLE, null_mut(), &mut raw) } != 0
        || !matches!(raw.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA)
    {
        return None;
    }
    // PDH_FMT_DOUBLE selects the doubleValue member of the returned union.
    let v = unsafe { raw.Anonymous.doubleValue };
    (v.is_finite() && v >= 0.).then_some(v)
}

fn convert(values: [Option<f64>; 5], primed: bool) -> Pressure {
    let [queue, pages, commit, seconds, idle] = values;
    // Idle time measures the fraction of the interval without disk work.
    // Subtracting it avoids counting parallel I/O requests multiple times.
    Pressure {
        queue,
        commit: commit.filter(|v| *v <= 100.),
        pages: pages.filter(|_| primed),
        latency: seconds
            .filter(|_| primed)
            .map(|v| v * 1000.)
            .filter(|v| v.is_finite()),
        busy: idle.filter(|v| primed && *v <= 100.).map(|v| 100. - v),
        handles: None,
    }
}

pub fn read() -> Pressure {
    thread_local! {
        static PROBE: RefCell<Probe> = RefCell::new(Probe::new());
    }
    PROBE.with(|p| p.borrow_mut().sample())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_read_keeps_gauges_and_defers_interval_counters() {
        let v = convert([Some(2.), Some(0.), Some(60.), Some(0.), Some(0.)], false);
        assert_eq!(v.queue, Some(2.));
        assert_eq!(v.commit, Some(60.));
        assert_eq!(v.pages, None);
        assert_eq!(v.latency, None);
        assert_eq!(v.busy, None);
    }

    #[test]
    fn converts_disk_units_and_preserves_missing_values() {
        let v = convert([None, Some(0.), None, Some(0.0125), Some(74.)], true);
        assert_eq!(v.pages, Some(0.));
        assert_eq!(v.latency, Some(12.5));
        assert_eq!(v.busy, Some(26.));
        let missing = convert([None; 5], true);
        assert_eq!(missing.latency, None);
        assert_eq!(missing.busy, None);
    }
}
