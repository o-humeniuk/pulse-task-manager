//! Short, memory-only process trends. Discard a series as soon as its identity disappears.
use crate::usage;
use std::collections::{HashMap, VecDeque};
use telemetry::{Key, Sample, pressure::Pressure};
const LIMIT: usize = 60;
#[derive(Clone, Copy, Default)]
struct Point {
    cpu: Option<f64>,
    mem: Option<f64>,
    io: Option<f64>,
    gpu: Option<f64>,
}
#[derive(Clone, Copy, Default)]
pub struct Reading {
    pub cpu: Option<f64>,
    pub ram: Option<f64>,
    pub local: Pressure,
}
#[derive(Default)]
pub struct Trends {
    series: HashMap<Key, VecDeque<Point>>,
    history: VecDeque<Reading>,
}
#[derive(Clone, Default)]
pub struct Suspect {
    pub key: Key,
    pub name: String,
    pub kind: Option<&'static str>,
    pub avg: Option<f64>,
    pub peak: Option<f64>,
    pub mem: Option<f64>,
    pub growth: Option<f64>,
    pub io: Option<f64>,
    pub threads: u32,
    pub samples: usize,
    pub bindings: Vec<u16>,
}
#[derive(Default)]
pub struct Report {
    pub rows: Vec<Suspect>,
    pub readings: Vec<Reading>,
    pub heading: String,
    pub suggestion: String,
    pub warn: bool,
}
pub fn workload(name: &str) -> Option<&'static str> {
    let name = name.to_ascii_lowercase();
    Some(match name.strip_suffix(".exe").unwrap_or(&name) {
        "vmmemwsl" | "wsl" | "wslservice" | "wslhost" | "wslrelay" | "wslg" | "wslhostproxy" => {
            "WSL"
        }
        "vmmem" | "vmwp" | "vmcompute" | "vmware-vmx" | "virtualboxvm" | "qemu-system-x86_64" => {
            "VM"
        }
        "docker" | "dockerd" | "docker desktop" | "com.docker.backend" | "com.docker.build"
        | "com.docker.proxy" | "containerd" | "docker-compose" | "podman" | "kubelet" => {
            "Containers"
        }
        "code" | "code - insiders" | "devenv" | "idea64" | "rider64" | "pycharm64"
        | "webstorm64" | "cursor" | "rust-analyzer" | "clion64" | "clangd" | "goland64"
        | "eclipse" | "zed" | "studio64" => "Editor",
        "cargo" | "rustc" | "cl" | "link" | "cmake" | "ninja" | "msbuild" | "gcc" | "g++"
        | "clang" | "go" | "javac" | "gradle" | "esbuild" | "git" | "vstest.console" => "Build",
        "node" | "deno" | "bun" | "java" | "javaw" | "python" | "python3" | "pythonw"
        | "dotnet" | "php" | "ruby" | "uv" | "iisexpress" => "Runtime",
        "postgres" | "mongod" | "redis-server" | "sqlservr" | "mysqld" | "mariadbd"
        | "elasticsearch" => "Database",
        "pwsh" | "powershell" | "bash" | "cmd" | "windowsterminal" => "Shell",
        _ => return None,
    })
}
fn mean(xs: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    let mut sum = 0.;
    let mut n = 0;
    for x in xs.flatten() {
        sum += x;
        n += 1
    }
    (n > 0).then(|| sum / n as f64)
}
impl Trends {
    pub fn series(&self, key: Key, i: usize) -> Vec<Option<f64>> {
        self.series
            .get(&key)
            .into_iter()
            .flatten()
            .map(|x| match i {
                0 => x.cpu,
                1 => x.mem,
                2 => x.io,
                _ => x.gpu,
            })
            .collect()
    }
    pub fn record(&mut self, s: &Sample) {
        if self.history.len() == LIMIT {
            self.history.pop_front();
        }
        self.history.push_back(Reading {
            cpu: s.cpu,
            ram: usage(s),
            local: s.pressure,
        });
        let mut next = HashMap::with_capacity(s.processes.len());
        for p in &s.processes {
            if p.key.birth == 0 {
                continue;
            }
            let mut points = self.series.remove(&p.key).unwrap_or_default();
            if points.len() == LIMIT {
                points.pop_front();
            }
            points.push_back(Point {
                cpu: p.cpu,
                mem: p.memory,
                io: p.disk,
                gpu: p.gpu,
            });
            next.insert(p.key, points);
        }
        self.series = next;
    }
    pub fn report(&self, s: &Sample, n: usize) -> Report {
        let mut result = Report {
            readings: self
                .history
                .iter()
                .skip(self.history.len().saturating_sub(n))
                .copied()
                .collect(),
            ..Default::default()
        };
        let mut bindings = HashMap::<u32, Vec<u16>>::new();
        for v in s.ports.iter().filter(|v| v.serving()) {
            bindings.entry(v.pid).or_default().push(v.number)
        }
        for p in &s.processes {
            let series = self.series.get(&p.key);
            let samples = series.map_or(0, |v| v.len().min(n));
            let points = || series.into_iter().flat_map(|v| v.iter().rev().take(n));
            let baseline = if samples >= 2 {
                points().last().and_then(|v| v.mem)
            } else {
                None
            };
            let growth = p.memory.zip(baseline).map(|(now, then)| now - then);
            let mut ports = bindings.remove(&p.key.pid).unwrap_or_default();
            ports.sort_unstable();
            ports.dedup();
            result.rows.push(Suspect {
                bindings: ports,
                key: p.key,
                name: p.name.clone(),
                kind: workload(&p.name),
                avg: mean(points().map(|v| v.cpu)),
                peak: points().filter_map(|v| v.cpu).reduce(f64::max),
                mem: p.memory,
                growth,
                io: mean(points().map(|v| v.io)),
                threads: p.threads,
                samples,
            });
        }
        result.assess();
        result
    }
}
impl Report {
    fn assess(&mut self) {
        let n = self.readings.len();
        let enough =
            |f: fn(&Reading) -> bool| self.readings.iter().filter(|r| f(r)).count() * 2 >= n;
        let (heading, tip, warning) = if n < 5 {
            (
                "Gathering samples",
                "Five samples are needed before Pulse can flag sustained pressure.",
                false,
            )
        } else if enough(|r| r.ram >= Some(90.) && r.local.pages >= Some(100.)) {
            (
                "Paging under memory pressure",
                "RAM ≥90% with ≥100 pages read/s. Sort by RAM or growth and inspect large working sets.",
                true,
            )
        } else if enough(|r| r.cpu >= Some(85.)) {
            (
                "Sustained CPU load",
                "CPU ≥85% for at least half the window. Sort by CPU avg and inspect the busiest processes.",
                true,
            )
        } else if enough(|r| r.local.latency >= Some(20.) && r.local.busy >= Some(70.)) {
            (
                "Slow disk transfers",
                "Disk ≥70% busy with ≥20 ms transfers. Check build outputs and competing I/O.",
                true,
            )
        } else if enough(|r| r.local.commit >= Some(90.)) {
            (
                "High memory commitment",
                "Committed memory ≥90% of its limit. Inspect growing processes and VM allocations.",
                true,
            )
        } else if enough(|r| r.ram >= Some(90.)) {
            (
                "Low available RAM",
                "Physical memory ≥90% used. Check large working sets and the shared WSL host.",
                true,
            )
        } else if !self
            .readings
            .iter()
            .any(|r| r.cpu.is_some() || r.ram.is_some())
        {
            (
                "Not available",
                "Waiting for readable Windows counters.",
                false,
            )
        } else {
            (
                "No sustained pressure detected",
                "Check peak CPU for bursts and RAM growth for rising working sets. Missing counters are skipped.",
                false,
            )
        };
        self.heading = heading.into();
        self.suggestion = tip.into();
        self.warn = warning;
    }
    pub fn sort(&mut self, col: usize, descending: bool) {
        let value = |r: &Suspect| match col {
            1 => r.avg,
            2 => r.peak,
            3 => r.mem,
            4 => r.growth,
            5 => r.io,
            crate::PID_COLUMN => Some(f64::from(r.key.pid)),
            _ => Some(r.threads as f64),
        };
        self.rows.sort_by(|a, b| {
            let cmp = if col == 0 {
                a.name.to_lowercase().cmp(&b.name.to_lowercase())
            } else {
                match (value(a), value(b)) {
                    (Some(x), Some(y)) => x.total_cmp(&y),
                    (None, Some(_)) => return std::cmp::Ordering::Greater,
                    (Some(_), None) => return std::cmp::Ordering::Less,
                    _ => std::cmp::Ordering::Equal,
                }
            };
            (if descending { cmp.reverse() } else { cmp }).then(a.key.pid.cmp(&b.key.pid))
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use telemetry::Process;
    fn frame(birth: u64, cpu: Option<f64>, memory: f64) -> Sample {
        Sample {
            cpu,
            processes: vec![Process {
                key: Key { pid: 70, birth },
                cpu,
                memory: Some(memory),
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    #[test]
    fn pid_sort_is_numeric_and_independent_of_usage() {
        let mut snapshot = frame(1, Some(8.), 1.);
        snapshot.processes.push(Process {
            key: Key { pid: 100, birth: 2 },
            cpu: Some(1.),
            ..Default::default()
        });
        let mut t = Trends::default();
        t.record(&snapshot);
        let mut report = t.report(&snapshot, 60);
        report.sort(crate::PID_COLUMN, true);
        assert_eq!(report.rows[0].key.pid, 100);
        report.sort(crate::PID_COLUMN, false);
        assert_eq!(report.rows[0].key.pid, 70);
    }
    #[test]
    fn pid_reuse_has_no_growth() {
        let mut t = Trends::default();
        t.record(&frame(1, Some(88.), 500.));
        let x = frame(2, None, 900.);
        t.record(&x);
        let r = t.report(&x, 60);
        assert_eq!(r.rows[0].growth, None);
        assert_eq!(r.rows[0].avg, None)
    }
    #[test]
    fn bounded_and_windowed() {
        let mut t = Trends::default();
        for i in 0..100 {
            t.record(&frame(1, Some(i as f64), i as f64))
        }
        let s = frame(1, Some(99.), 99.);
        let r = t.report(&s, 15);
        assert_eq!(r.rows[0].growth, Some(14.));
        assert_eq!(r.rows[0].avg, Some(92.));
        assert!(r.warn);
        assert_eq!(t.report(&s, 60).rows[0].samples, 60);
        t.record(&Sample::default());
        assert!(t.series.is_empty());
    }
    #[test]
    fn spikes_are_not_sustained() {
        let mut t = Trends::default();
        let low = frame(1, Some(10.), 0.);
        for _ in 0..10 {
            t.record(&low)
        }
        t.record(&frame(1, Some(99.), 0.));
        assert!(!t.report(&low, 15).warn)
    }
    #[test]
    fn do_not_attribute_shared_vm_to_docker() {
        assert_eq!(workload("VmmemWSL"), Some("WSL"));
        assert_eq!(workload("vmmem"), Some("VM"));
        assert_eq!(workload("Docker Desktop.exe"), Some("Containers"));
        assert_eq!(workload("my-docker-helper"), None)
    }
}
