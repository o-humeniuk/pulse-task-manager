//! Friendly names for processes with a generic executable name. Java names
//! come from the status file each JVM publishes in the user's temp folder.
//! Only the main class or JAR name is kept. Arguments are never stored.
use crate::{Key, Process};
use std::{
    collections::HashMap,
    fs,
    os::windows::fs::MetadataExt,
    path::Path,
    ptr::{null, null_mut},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::System::Services::*;

const MAX_FILE: u64 = 1024 * 1024;
/// A JVM may still be starting when it is first seen.
const ATTEMPTS: u32 = 10;
const SERVICE_AGE: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct Names {
    java: HashMap<Key, (String, u32)>,
    services: HashMap<u32, String>,
    // The FILETIME identifies PIDs that were reused after this list was read.
    read: Option<(Instant, u64)>,
}

impl Names {
    /// Call once per sample before `label`.
    pub fn refresh(&mut self) {
        if self.read.is_none_or(|(t, _)| t.elapsed() >= SERVICE_AGE) {
            self.read = Some((Instant::now(), now()));
            self.services = services();
        }
    }
    pub fn label(&mut self, p: &Process) -> String {
        if is_java(&p.name) && p.key.birth != 0 {
            let (name, tries) = self.java.entry(p.key).or_default();
            if name.is_empty() && *tries < ATTEMPTS {
                *tries += 1;
                *name = java_name(p.key).unwrap_or_default();
            }
            if !name.is_empty() {
                return name.clone();
            }
        }
        if self.read.is_some_and(|(_, at)| p.key.birth <= at) {
            return self.services.get(&p.key.pid).cloned().unwrap_or_default();
        }
        String::new()
    }
    /// A service can delegate its sockets to a child, as PostgreSQL does.
    pub fn inherit(&self, processes: &mut [Process]) {
        let hosts: HashMap<_, _> = processes
            .iter()
            .filter(|p| {
                !p.name.eq_ignore_ascii_case("svchost.exe")
                    && !p.label.contains(", ")
                    && self.services.get(&p.key.pid) == Some(&p.label)
            })
            .map(|p| (p.key.pid, (p.key.birth, p.label.clone())))
            .collect();
        for p in processes.iter_mut().filter(|p| p.label.is_empty()) {
            // An older parent is required because its PID may have been reused.
            if let Some((birth, label)) = hosts.get(&p.parent)
                && *birth <= p.key.birth
                && (*birth != 0 || p.key.birth == 0)
            {
                p.label.clone_from(label)
            }
        }
    }
    pub fn retain(&mut self, live: impl Fn(&Key) -> bool) {
        self.java.retain(|k, _| live(k));
    }
}

fn is_java(name: &str) -> bool {
    name.eq_ignore_ascii_case("java.exe") || name.eq_ignore_ascii_case("javaw.exe")
}

fn now() -> u64 {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    (unix.as_nanos() / 100) as u64 + 116_444_736_000_000_000
}

fn java_name(key: Key) -> Option<String> {
    for dir in fs::read_dir(std::env::temp_dir()).ok()?.flatten() {
        if !dir.file_name().to_string_lossy().starts_with("hsperfdata_") {
            continue;
        }
        if let Some(name) = read_name(&dir.path().join(key.pid.to_string()), key.birth) {
            return Some(name);
        }
    }
    None
}

fn read_name(path: &Path, birth: u64) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    // A crashed JVM can leave a file behind for a PID that is now reused.
    if !meta.is_file()
        || meta.len() > MAX_FILE
        || meta.creation_time().max(meta.last_write_time()) < birth
    {
        return None;
    }
    short_name(&java_command(&fs::read(path).ok()?)?)
}

/// Finds `sun.rt.javaCommand` in HotSpot performance data, format 2.
fn java_command(data: &[u8]) -> Option<String> {
    let int = |at: usize| {
        let b = data.get(at..at.checked_add(4)?)?;
        usize::try_from(i32::from_le_bytes(b.try_into().ok()?)).ok()
    };
    // Magic, little-endian marker and major version.
    if data.get(..6)? != [0xca, 0xfe, 0xc0, 0xc0, 1, 2] {
        return None;
    }
    let mut at = int(24)?;
    for _ in 0..int(28)? {
        let len = int(at)?;
        if len < 20 {
            return None;
        }
        let entry = data.get(at..at.checked_add(len)?)?;
        let text = |from: usize| {
            let b = entry.get(from..)?;
            Some(&b[..b.iter().position(|v| *v == 0).unwrap_or(b.len())])
        };
        if text(int(at + 4)?)? == b"sun.rt.javaCommand" {
            let value = String::from_utf8_lossy(text(int(at + 16)?)?).into_owned();
            return (!value.is_empty()).then_some(value);
        }
        at += len;
    }
    None
}

/// Reduces a Java command to its class or JAR name and drops all arguments.
fn short_name(command: &str) -> Option<String> {
    let command = command.trim();
    let first = command.split_whitespace().next()?;
    let class = first.rsplit('/').next()?;
    let is_class = !first.to_ascii_lowercase().ends_with(".jar")
        && first
            .chars()
            .all(|c| c.is_alphanumeric() || "._$/-".contains(c));
    let name = if is_class {
        match class {
            "org.codehaus.plexus.classworlds.launcher.Launcher" => "Maven",
            "org.apache.catalina.startup.Bootstrap" => "Tomcat",
            _ => {
                let mut parts = class.rsplitn(3, '.');
                let last = parts.next()?;
                match (last, parts.next()) {
                    // These say nothing without the package.
                    ("Main" | "App" | "Application" | "Launcher", Some(package)) => {
                        &class[class.len() - last.len() - package.len() - 1..]
                    }
                    _ => last,
                }
            }
        }
    } else {
        // A JAR path can contain spaces.
        let end = command.to_ascii_lowercase().find(".jar")? + 4;
        command[..end].rsplit(['/', '\\']).next()?
    };
    let name: String = name.chars().filter(|c| !c.is_control()).take(120).collect();
    (!name.is_empty()).then_some(name)
}

struct Manager(SC_HANDLE);
impl Drop for Manager {
    fn drop(&mut self) {
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

/// Running services by PID. A shared host lists every service it runs.
fn services() -> HashMap<u32, String> {
    let mut found = HashMap::<u32, Vec<String>>::new();
    // SAFETY: the buffer is aligned for the returned structures and outlives
    // every string pointer that Windows places inside it.
    unsafe {
        let m = Manager(OpenSCManagerW(null(), null(), SC_MANAGER_ENUMERATE_SERVICE));
        if m.0.is_null() {
            return HashMap::new();
        }
        let mut buffer = vec![0u64; 32 * 1024];
        let (mut needed, mut count, mut resume) = (0, 0, 0);
        loop {
            let ok = EnumServicesStatusExW(
                m.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                buffer.as_mut_ptr().cast(),
                (buffer.len() * 8) as u32,
                &mut needed,
                &mut count,
                &mut resume,
                null_mut(),
            ) != 0;
            let rows = std::slice::from_raw_parts(
                buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                count as usize,
            );
            for row in rows {
                let pid = row.ServiceStatusProcess.dwProcessId;
                if pid == 0 || row.lpServiceName.is_null() {
                    continue;
                }
                let mut n = 0;
                while *row.lpServiceName.add(n) != 0 {
                    n += 1
                }
                let name = std::slice::from_raw_parts(row.lpServiceName, n);
                found
                    .entry(pid)
                    .or_default()
                    .push(String::from_utf16_lossy(name));
            }
            // More data is reported as a failure with a resume position.
            if ok || resume == 0 || count == 0 {
                break;
            }
            count = 0;
        }
    }
    found
        .into_iter()
        .map(|(pid, mut names)| {
            names.sort();
            (pid, names.join(", "))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perf_data(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut data = vec![0xca, 0xfe, 0xc0, 0xc0, 1, 2, 0, 1];
        data.resize(24, 0);
        data.extend(32i32.to_le_bytes());
        data.extend((entries.len() as i32).to_le_bytes());
        for (name, value) in entries {
            let start = 20 + name.len() + 1;
            let len = (start + value.len() + 1).next_multiple_of(8);
            let from = data.len();
            for v in [len, 20, value.len() + 1] {
                data.extend((v as i32).to_le_bytes());
            }
            data.extend([b'B', 0, 5, 1]);
            data.extend((start as i32).to_le_bytes());
            data.extend(name.bytes());
            data.push(0);
            data.extend(value.bytes());
            data.resize(from + len, 0);
        }
        data
    }

    #[test]
    fn finds_the_java_command() {
        let data = perf_data(&[
            ("java.version", "21"),
            ("sun.rt.javaCommand", "a.b.Orders --password=x"),
        ]);
        assert_eq!(java_command(&data).unwrap(), "a.b.Orders --password=x");
        assert_eq!(java_command(&perf_data(&[("other", "x")])), None);
        // Every truncated file has to be rejected or read without a panic.
        for n in 0..data.len() {
            let _ = java_command(&data[..n]);
        }
        let mut endless = data.clone();
        endless[32..36].fill(0);
        assert_eq!(java_command(&endless), None);
        let mut negative = data;
        negative[24..28].fill(0xff);
        assert_eq!(java_command(&negative), None);
    }

    #[test]
    fn keeps_only_the_name() {
        for (command, want) in [
            (
                "ca.x.OrdersApplication --password=secret",
                "OrdersApplication",
            ),
            (
                "org.codehaus.plexus.classworlds.launcher.Launcher x",
                "Maven",
            ),
            ("org.apache.catalina.startup.Bootstrap start", "Tomcat"),
            ("com.acme.billing.Main a.jar", "billing.Main"),
            ("Main", "Main"),
            ("my.module/com.acme.Server", "Server"),
            (
                r"C:\My Apps\orders-1.2.jar --token=secret",
                "orders-1.2.jar",
            ),
            ("target/orders.JAR --x", "orders.JAR"),
        ] {
            assert_eq!(short_name(command).as_deref(), Some(want), "{command}");
        }
        assert_eq!(short_name("  "), None);
    }

    #[test]
    fn ignores_files_older_than_the_process() {
        let path = std::env::temp_dir().join(format!("pulse-names-{}", std::process::id()));
        fs::write(&path, perf_data(&[("sun.rt.javaCommand", "a.Orders")])).unwrap();
        let current = read_name(&path, now() - 600_000_000);
        let stale = read_name(&path, now() + 600_000_000);
        fs::remove_file(&path).unwrap();
        assert_eq!(current.as_deref(), Some("Orders"));
        assert_eq!(stale, None);
    }

    #[test]
    fn children_inherit_a_dedicated_service() {
        let mut names = Names::default();
        for (pid, name) in [(10, "db"), (20, "Dnscache"), (30, "A, B")] {
            names.services.insert(pid, name.into());
        }
        let p = |pid, birth, parent, name: &str, label: &str| Process {
            key: Key { pid, birth },
            parent,
            name: name.into(),
            label: label.into(),
            ..Default::default()
        };
        let mut all = [
            p(10, 5, 1, "pg_ctl.exe", "db"),
            p(20, 5, 1, "svchost.exe", "Dnscache"),
            p(30, 5, 1, "lsass.exe", "A, B"),
            p(11, 6, 10, "postgres.exe", ""),
            p(12, 4, 10, "older.exe", ""),
            p(21, 6, 20, "child.exe", ""),
            p(31, 6, 30, "child.exe", ""),
            p(13, 6, 10, "java.exe", "Orders"),
        ];
        names.inherit(&mut all);
        let labels: Vec<_> = all[3..].iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, ["db", "", "", "", "Orders"]);
    }

    #[test]
    fn lists_running_services() {
        let all = services();
        assert!(!all.is_empty());
        assert!(all.iter().all(|(pid, name)| *pid != 0 && !name.is_empty()));
    }
}
