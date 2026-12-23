use std::{
    collections::{HashMap, HashSet},
    mem::{size_of, size_of_val},
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    NetworkManagement::IpHelper::*,
    Networking::WinSock::*,
    System::{
        Diagnostics::ToolHelp::*, Performance::*, ProcessStatus::*,
        RemoteDesktop::ProcessIdToSessionId, SystemInformation::*, Threading::*,
    },
    UI::WindowsAndMessaging::*,
};
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn string(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|v| *v == 0).unwrap_or(w.len())])
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub pid: u32,
    pub birth: u64,
}
#[derive(Clone, Default, Debug)]
pub struct Process {
    pub key: Key,
    pub name: String,
    /// Java application or Windows service names. Empty if unknown.
    pub label: String,
    pub parent: u32,
    pub app: bool,
    pub system: bool,
    pub eco: bool,
    pub threads: u32,
    pub cpu: Option<f64>,
    pub memory: Option<f64>,
    pub disk: Option<f64>,
    pub gpu: Option<f64>,
    pub net: Option<f64>,
}
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub pid: u32,
    pub protocol: String,
    pub address: String,
    pub number: u16,
    pub state: String,
    pub remote: String,
}
#[derive(Default, Clone)]
pub struct Sample {
    pub pressure: pressure::Pressure,
    pub temps: Vec<(String, f64)>,
    pub processes: Vec<Process>,
    pub cpu: Option<f64>,
    pub kernel: Option<f64>,
    pub total: f64,
    pub used: f64,
    pub disk: Option<f64>,
    pub net: Option<f64>,
    pub gpu: Option<f64>,
    pub vram: Option<f64>,
    pub cores: Vec<f64>,
    pub disks: Vec<(String, f64)>,
    pub adapters: Vec<(String, f64)>,
    pub ports: Vec<Port>,
    pub ports_ok: bool,
}
struct Handle(HANDLE);
impl Handle {
    fn take(h: HANDLE) -> Option<Self> {
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(h))
        }
    }
    fn open(pid: u32, flags: u32) -> Option<Self> {
        Self::take(unsafe { OpenProcess(flags, 0, pid) })
    }
    fn times(&self) -> Option<(u64, u64)> {
        let mut t = [FILETIME::default(); 4];
        unsafe {
            (GetProcessTimes(self.0, &mut t[0], &mut t[1], &mut t[2], &mut t[3]) != 0)
                .then(|| (ticks(t[0]), ticks(t[2]) + ticks(t[3])))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn ticks(t: FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}
unsafe extern "system" fn visible(hwnd: HWND, data: LPARAM) -> i32 {
    unsafe {
        if IsWindowVisible(hwnd) != 0
            && GetWindowTextLengthW(hwnd) > 0
            && GetWindow(hwnd, GW_OWNER).is_null()
        {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            (*(data as *mut HashSet<u32>)).insert(pid);
        }
        1
    }
}

struct Counters {
    query: PDH_HQUERY,
    handles: [PDH_HCOUNTER; 5],
}
impl Drop for Counters {
    fn drop(&mut self) {
        if !self.query.is_null() {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}
impl Counters {
    fn new() -> Self {
        unsafe {
            let mut c = Self {
                query: null_mut(),
                handles: [null_mut(); 5],
            };
            if PdhOpenQueryW(null(), 0, &mut c.query) == 0 {
                for (i, path) in [
                    r"\Processor(*)\% Processor Time",
                    r"\PhysicalDisk(*)\Disk Bytes/sec",
                    r"\Network Interface(*)\Bytes Total/sec",
                    r"\GPU Engine(*)\Utilization Percentage",
                    r"\GPU Adapter Memory(*)\Dedicated Usage",
                ]
                .iter()
                .enumerate()
                {
                    PdhAddEnglishCounterW(c.query, wide(path).as_ptr(), 0, &mut c.handles[i]);
                }
            }
            c
        }
    }
    fn values(&self, i: usize) -> Vec<(String, f64)> {
        unsafe {
            let h = self.handles[i];
            let mut bytes = 0;
            let mut count = 0;
            if h.is_null()
                || PdhGetFormattedCounterArrayW(
                    h,
                    PDH_FMT_DOUBLE,
                    &mut bytes,
                    &mut count,
                    null_mut(),
                ) != PDH_MORE_DATA
            {
                return vec![];
            }
            let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
            let ptr = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut bytes, &mut count, ptr) != 0 {
                return vec![];
            }
            std::slice::from_raw_parts(ptr, count as usize)
                .iter()
                .filter_map(|item| {
                    let v = item.FmtValue.Anonymous.doubleValue;
                    if item.FmtValue.CStatus > 1 || !v.is_finite() || item.szName.is_null() {
                        return None;
                    }
                    let mut len = 0;
                    while *item.szName.add(len) != 0 {
                        len += 1
                    }
                    let name =
                        String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, len));
                    (name != "_Total").then_some((name, v.max(0.)))
                })
                .collect()
        }
    }
    fn fill(&self, out: &mut Sample) -> HashMap<u32, f64> {
        unsafe {
            let mut gpu = HashMap::<u32, f64>::new();
            if self.query.is_null() || PdhCollectQueryData(self.query) != 0 {
                return gpu;
            }
            let mut cores = self.values(0);
            cores.sort_by_key(|x| x.0.parse::<usize>().unwrap_or(usize::MAX));
            out.cores = cores.into_iter().map(|p| p.1).collect();
            out.disks = self.values(1);
            out.adapters = self.values(2);
            fn sum(v: &[(String, f64)]) -> Option<f64> {
                (!v.is_empty()).then(|| v.iter().map(|p| p.1).sum())
            }
            out.disk = sum(&out.disks);
            out.net = sum(&out.adapters);
            out.vram = sum(&self.values(4));
            let mut engines = HashMap::<String, f64>::new();
            for (key, v) in self.values(3) {
                if let Some((pid, engine)) =
                    key.strip_prefix("pid_").and_then(|s| s.split_once('_'))
                    && let Ok(pid) = pid.parse::<u32>()
                {
                    *engines.entry(engine.to_string()).or_default() += v;
                    let x = gpu.entry(pid).or_default();
                    *x = x.max(v);
                }
            }
            out.gpu = engines
                .values()
                .copied()
                .reduce(f64::max)
                .map(|v| v.min(100.));
            gpu
        }
    }
}

fn ports() -> (Vec<Port>, bool) {
    use std::net::{Ipv4Addr, Ipv6Addr};
    let v4 = |a: u32| Ipv4Addr::from(a.to_ne_bytes()).to_string();
    let v6 = |a: [u8; 16]| Ipv6Addr::from(a).to_string();
    let port = |p: u32| u16::from_be(p as u16);
    let mut out = vec![];
    let mut ok = true;
    for (tcp, ip6) in [(true, false), (true, true), (false, false), (false, true)] {
        let af = if ip6 { AF_INET6 } else { AF_INET } as u32;
        let fetch = |p, n| unsafe {
            if tcp {
                GetExtendedTcpTable(p, n, 0, af, TCP_TABLE_OWNER_PID_ALL, 0)
            } else {
                GetExtendedUdpTable(p, n, 0, af, UDP_TABLE_OWNER_PID, 0)
            }
        };
        let mut buf = vec![0u32; 256];
        let mut bytes = 1024;
        let mut status = fetch(buf.as_mut_ptr().cast(), &mut bytes);
        for _ in 0..3 {
            if status != ERROR_INSUFFICIENT_BUFFER {
                break;
            }
            buf.resize((bytes as usize).div_ceil(4), 0);
            status = fetch(buf.as_mut_ptr().cast(), &mut bytes);
        }
        if status != 0 {
            ok = false;
            continue;
        }
        let n = buf[0] as usize;
        macro_rules! rows {
            ($t:ty) => {{
                if n > size_of_val(&buf[1..]) / size_of::<$t>() {
                    ok = false;
                    continue;
                }
                // IP Helper owner-PID rows have four-byte alignment and follow the DWORD count.
                unsafe { std::slice::from_raw_parts(buf[1..].as_ptr().cast::<$t>(), n) }
            }};
        }
        let mut push = |pid, addr, p, remote: String, rp, state: u32| {
            let st = [
                "Bound",
                "Closed",
                "Listen",
                "SYN sent",
                "SYN received",
                "Established",
                "FIN wait 1",
                "FIN wait 2",
                "Close wait",
                "Closing",
                "Last ACK",
                "Time wait",
                "Delete",
            ];
            out.push(Port {
                pid,
                address: addr,
                number: port(p),
                protocol: if tcp { "TCP" } else { "UDP" }.into(),
                state: st.get(state as usize).unwrap_or(&"Unknown").to_string(),
                remote: if rp == 0 {
                    String::new()
                } else if ip6 {
                    format!("[{remote}]:{}", port(rp))
                } else {
                    format!("{remote}:{}", port(rp))
                },
            });
        };
        match (tcp, ip6) {
            (true, false) => {
                for r in rows!(MIB_TCPROW_OWNER_PID) {
                    push(
                        r.dwOwningPid,
                        v4(r.dwLocalAddr),
                        r.dwLocalPort,
                        v4(r.dwRemoteAddr),
                        r.dwRemotePort,
                        r.dwState,
                    )
                }
            }
            (true, true) => {
                for r in rows!(MIB_TCP6ROW_OWNER_PID) {
                    push(
                        r.dwOwningPid,
                        v6(r.ucLocalAddr),
                        r.dwLocalPort,
                        v6(r.ucRemoteAddr),
                        r.dwRemotePort,
                        r.dwState,
                    )
                }
            }
            (false, false) => {
                for r in rows!(MIB_UDPROW_OWNER_PID) {
                    push(
                        r.dwOwningPid,
                        v4(r.dwLocalAddr),
                        r.dwLocalPort,
                        String::new(),
                        0,
                        0,
                    )
                }
            }
            (false, true) => {
                for r in rows!(MIB_UDP6ROW_OWNER_PID) {
                    push(
                        r.dwOwningPid,
                        v6(r.ucLocalAddr),
                        r.dwLocalPort,
                        String::new(),
                        0,
                        0,
                    )
                }
            }
        }
    }
    (out, ok)
}
pub struct Sampler {
    last: Option<(u64, u64, u64, Instant)>,
    prior: HashMap<Key, (u64, Option<u64>)>,
    counters: Counters,
    names: names::Names,
}
impl Default for Sampler {
    fn default() -> Self {
        Self {
            last: None,
            prior: HashMap::new(),
            counters: Counters::new(),
            names: names::Names::default(),
        }
    }
}
fn ratio(v: u64, t: u64) -> Option<f64> {
    (t > 0).then(|| (100. * v as f64 / t as f64).min(100.))
}
impl Sampler {
    pub fn read(&mut self) -> Sample {
        unsafe {
            let mut s = Sample {
                temps: history::temperatures(),
                pressure: pressure::read(),
                ..Default::default()
            };
            let gpu = self.counters.fill(&mut s);
            let mut m = MEMORYSTATUSEX {
                dwLength: size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            if GlobalMemoryStatusEx(&mut m) != 0 {
                s.total = m.ullTotalPhys as f64;
                s.used = (m.ullTotalPhys - m.ullAvailPhys) as f64;
            }
            let mut a = FILETIME::default();
            let mut b = a;
            let mut c = a;
            let mut elapsed = 0.;
            let mut total = 0;
            if GetSystemTimes(&mut a, &mut b, &mut c) != 0 {
                let now = (ticks(a), ticks(b), ticks(c), Instant::now());
                if let Some(old) = self.last {
                    let idle = now.0.saturating_sub(old.0);
                    let kernel = now.1.saturating_sub(old.1);
                    total = kernel + now.2.saturating_sub(old.2);
                    elapsed = now.3.duration_since(old.3).as_secs_f64();
                    s.cpu = ratio(total.saturating_sub(idle), total);
                    s.kernel = ratio(kernel.saturating_sub(idle), total);
                }
                self.last = Some(now);
            }
            (s.ports, s.ports_ok) = ports();
            let mut apps = HashSet::<u32>::new();
            EnumWindows(Some(visible), (&mut apps as *mut HashSet<u32>) as isize);
            let Some(snap) = Handle::take(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)) else {
                return s;
            };
            let mut row = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut valid = Process32FirstW(snap.0, &mut row);
            let mut next = HashMap::new();
            self.names.refresh();
            while valid != 0 {
                let pid = row.th32ProcessID;
                let mut p = Process {
                    key: Key { pid, birth: 0 },
                    name: string(&row.szExeFile),
                    parent: row.th32ParentProcessID,
                    app: apps.contains(&pid),
                    threads: row.cntThreads,
                    system: true,
                    gpu: gpu.get(&pid).copied(),
                    ..Default::default()
                };
                if let Some(h) = Handle::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)
                    && let Some((birth, cpu)) = h.times()
                {
                    p.key.birth = birth;
                    let mut session = 0;
                    p.system = ProcessIdToSessionId(pid, &mut session) == 0 || session == 0;
                    let mut mem = PROCESS_MEMORY_COUNTERS::default();
                    let bytes = size_of_val(&mem) as u32;
                    if K32GetProcessMemoryInfo(h.0, &mut mem, bytes) != 0 {
                        p.memory = Some(mem.WorkingSetSize as f64)
                    }
                    let mut io = IO_COUNTERS::default();
                    let io = (GetProcessIoCounters(h.0, &mut io) != 0)
                        .then_some(io.ReadTransferCount + io.WriteTransferCount);
                    let mut power = PROCESS_POWER_THROTTLING_STATE {
                        Version: 1,
                        ..Default::default()
                    };
                    p.eco = GetProcessInformation(
                        h.0,
                        ProcessPowerThrottling,
                        (&mut power as *mut PROCESS_POWER_THROTTLING_STATE).cast(),
                        size_of_val(&power) as u32,
                    ) != 0
                        && power.StateMask & 1 != 0;
                    if let Some((old, prev)) = self.prior.get(&p.key) {
                        p.cpu = ratio(cpu.saturating_sub(*old), total);
                        if let (Some(v), Some(last)) = (io, prev)
                            && elapsed > 0.
                        {
                            p.disk = Some(v.saturating_sub(*last) as f64 / elapsed)
                        }
                    }
                    next.insert(p.key, (cpu, io));
                }
                p.label = self.names.label(&p);
                s.processes.push(p);
                valid = Process32NextW(snap.0, &mut row);
            }
            self.names.inherit(&mut s.processes);
            self.names.retain(|k| next.contains_key(k));
            self.prior = next;
            s
        }
    }
}
#[test]
fn ratios() {
    assert_eq!(ratio(12, 48), Some(25.));
    assert_eq!(ratio(0, 0), None);
    assert_eq!(ratio(100, 99), Some(100.));
}
mod actions;
pub mod docker;
pub mod endpoint;
pub mod history;
mod names;
pub mod power;
pub mod pressure;
pub mod wsl;
pub use actions::*;
pub mod locks;
