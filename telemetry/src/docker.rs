//! Single local Docker Desktop sample. Call only on explicit user request,
//! from a worker thread. No startup probe, background polling or context lookup.
use std::{
    ffi::{OsString, c_void},
    io::{self, Read},
    os::windows::{ffi::OsStringExt, io::AsRawHandle, process::CommandExt},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::ERROR_BROKEN_PIPE,
    System::{SystemInformation::GetWindowsDirectoryW, Threading::CREATE_NO_WINDOW},
};

fn cli_path() -> Result<PathBuf, String> {
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath},
    };
    let mut p = null_mut();
    // The Windows known-folder API returns a terminated UTF-16 allocation.
    unsafe {
        let code = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, null_mut(), &mut p);
        if code < 0 || p.is_null() {
            CoTaskMemFree(p.cast());
            return Err("Not available. Cannot resolve the application directory".into());
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1
        }
        let root = OsString::from_wide(std::slice::from_raw_parts(p, n));
        CoTaskMemFree(p.cast());
        Ok(PathBuf::from(root).join(r"Docker\Docker\resources\bin\docker.exe"))
    }
}
const ENGINE: &str = "npipe:////./pipe/docker_engine";
const FORMAT: &str =
    "{{.ID}}\t{{.Name}}\t{{.CPUPerc}}\t{{.MemUsage}}\t{{.NetIO}}\t{{.BlockIO}}\t{{.PIDs}}";
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_BYTES: usize = 256 * 1024;
const MAX_ROWS: usize = 1024;
const INVALID: &str = "Not available. Unexpected Docker statistics format";
const LIMIT: &str = "Not available. Docker snapshot exceeded the size limit";
const UNAVAILABLE: &str =
    "Not available. Check that the local Docker engine is running and accessible";

#[derive(Clone, Debug)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub cpu: f64,
    pub memory: String,
    pub net: String,
    pub io: String,
    pub pids: String,
}

fn parse(bytes: &[u8]) -> Result<Vec<Container>, String> {
    if bytes.len() > MAX_BYTES {
        return Err(LIMIT.into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| INVALID)?;
    let mut rows = Vec::new();
    for line in text.lines().filter(|s| !s.is_empty()) {
        if rows.len() == MAX_ROWS {
            return Err(LIMIT.into());
        }
        let mut fields = line.split('\t');
        let mut next = || {
            fields
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
                .ok_or(INVALID)
        };
        let id = next()?;
        let name = next()?;
        let cpu = next()?
            .strip_suffix('%')
            .ok_or(INVALID)?
            .parse::<f64>()
            .map_err(|_| INVALID)?;
        let memory = next()?;
        let net = next()?;
        let io = next()?;
        let pids = fields.next().ok_or(INVALID)?.trim();
        let pids = if pids.is_empty() || pids == "--" {
            "—"
        } else if pids.parse::<u64>().is_ok() {
            pids
        } else {
            return Err(INVALID.into());
        };
        if fields.next().is_some()
            || !(12..=64).contains(&id.len())
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            || !cpu.is_finite()
            || cpu < 0.0
        {
            return Err(INVALID.into());
        }
        // Docker can report >100% when a container uses several CPUs.
        rows.push(Container {
            id: id.into(),
            name: name.into(),
            cpu,
            memory: memory.into(),
            net: net.into(),
            io: io.into(),
            pids: pids.into(),
        });
    }
    Ok(rows)
}

// Avoid a blocking reader thread that could outlive the deadline. This is
// the sole reader of the private pipe created by Command::stdout.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn PeekNamedPipe(
        pipe: *mut c_void,
        buffer: *mut c_void,
        size: u32,
        read: *mut u32,
        available: *mut u32,
        left: *mut u32,
    ) -> i32;
}

fn available(pipe: &ChildStdout) -> Result<usize, String> {
    let mut bytes = 0;
    // SAFETY: pipe owns the live handle throughout and only the count is requested.
    let ok = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            &mut bytes,
            null_mut(),
        )
    };
    if ok == 0 && io::Error::last_os_error().raw_os_error() != Some(ERROR_BROKEN_PIPE as i32) {
        return Err(UNAVAILABLE.into());
    }
    Ok(bytes as usize)
}

struct StatsChild(Child);

impl Drop for StatsChild {
    fn drop(&mut self) {
        // A timeout or malformed response can arrive while our CLI is alive.
        if !matches!(self.0.try_wait(), Ok(Some(_))) && self.0.kill().is_ok() {
            let _ = self.0.wait();
        }
    }
}

impl StatsChild {
    fn collect(&mut self, start: Instant) -> Result<Vec<u8>, String> {
        let mut pipe = self.0.stdout.take().ok_or(UNAVAILABLE)?;
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 8192];
        while start.elapsed() < TIMEOUT {
            let status = self.0.try_wait().map_err(|_| UNAVAILABLE)?;
            let ready = available(&pipe)?;
            if ready > MAX_BYTES - bytes.len() {
                return Err(LIMIT.into());
            }
            if ready > 0 {
                let len = ready.min(chunk.len());
                let n = pipe.read(&mut chunk[..len]).map_err(|_| UNAVAILABLE)?;
                if n == 0 {
                    return Err(UNAVAILABLE.into());
                }
                bytes.extend_from_slice(&chunk[..n]);
            } else if let Some(exit) = status {
                return if exit.success() {
                    Ok(bytes)
                } else {
                    Err(UNAVAILABLE.into())
                };
            } else {
                thread::sleep(Duration::from_millis(40));
            }
        }
        Err("Not available. Local Docker snapshot timed out".into())
    }
}

pub fn snapshot() -> Result<Vec<Container>, String> {
    let cli = cli_path()?;
    if !cli.is_file() {
        return Err(
            "Not available. Docker Desktop CLI was not found in its standard location".into(),
        );
    }
    let bin = cli.parent().ok_or(UNAVAILABLE)?;
    let empty_config = bin.join(".pulse-empty-config");
    if empty_config.try_exists().map_err(|_| UNAVAILABLE)? {
        return Err("Not available. Could not isolate Docker configuration".into());
    }

    let mut windows = [0u16; 512];
    // SAFETY: the buffer length passed to Windows is in UTF-16 code units.
    let n = unsafe { GetWindowsDirectoryW(windows.as_mut_ptr(), windows.len() as u32) } as usize;
    if n == 0 || n >= windows.len() {
        return Err(UNAVAILABLE.into());
    }
    let bytes = run_local(
        Command::new(&cli)
            .current_dir(bin)
            .env_clear()
            .env("SystemRoot", OsString::from_wide(&windows[..n]))
            .env("OTEL_SDK_DISABLED", "true")
            .env("DOCKER_CLI_HINTS", "false")
            .arg("--config")
            .arg(empty_config)
            .args([
                "--host",
                ENGINE,
                "stats",
                "--no-stream",
                "--no-trunc",
                "--format",
                FORMAT,
            ]),
    )?;
    parse(&bytes)
}
pub(super) fn run_local(command: &mut Command) -> Result<Vec<u8>, String> {
    let start = Instant::now();
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| "Not available. Could not start the local Docker CLI")?;
    StatsChild(child).collect(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: &str = "abcdef012345\tworker-1\t215.30%\t42MiB / 1GiB\t0B / 1kB\t3kB / 0B\t8\r\n";

    #[test]
    fn reads_only_formatted_stats() {
        let rows = parse(ROW.as_bytes()).unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.id, "abcdef012345");
        assert_eq!(row.name, "worker-1");
        assert_eq!(row.cpu, 215.30);
        assert_eq!(row.memory, "42MiB / 1GiB");
        assert_eq!(row.net, "0B / 1kB");
        assert_eq!(row.io, "3kB / 0B");
        assert_eq!(row.pids, "8");
        assert_eq!(
            parse(ROW.replace("\t8\r", "\t\r").as_bytes()).unwrap()[0].pids,
            "—"
        );
        assert!(parse(b"\r\n").unwrap().is_empty());
    }

    #[test]
    fn rejects_malformed_or_oversized_responses() {
        for bad in ["NaN%", "-1%", "inf%", "12", ""] {
            assert!(parse(ROW.replace("215.30%", bad).as_bytes()).is_err());
        }
        assert!(parse(b"missing fields").is_err());
        assert!(parse(ROW.replace("\r\n", "\textra\n").as_bytes()).is_err());
        assert!(parse(&[0xff]).is_err());
        assert!(parse(ROW.repeat(MAX_ROWS + 1).as_bytes()).is_err());
        assert!(parse(&vec![b' '; MAX_BYTES + 1]).is_err());
    }
}
