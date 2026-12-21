//! On-demand local lock inspection and port export. Invoke on a worker.
use super::*;
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
        process::CommandExt,
    },
    path::{Component, Path, PathBuf, Prefix},
    process::Command,
};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW},
    System::RestartManager::*,
};

fn win_error(code: u32) -> String {
    io::Error::from_raw_os_error(code as i32).to_string()
}

fn is_link(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

// Reject network shares, mapped network drives, device paths, alternate data
// streams and reparse points before enumerating or opening a user selection.
fn local_path(path: &Path, creating: bool) -> Result<PathBuf, String> {
    let bad = "Choose a local file or folder on a drive";
    if path.as_os_str().is_empty() {
        return Err(bad.into());
    }
    let full = std::path::absolute(path).map_err(|e| e.to_string())?;
    let mut parts = full.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(bad.into());
    };
    let Prefix::Disk(drive) = prefix.kind() else {
        return Err(bad.into());
    };
    if parts.next() != Some(Component::RootDir) {
        return Err(bad.into());
    }
    let root = [u16::from(drive), 58, 92, 0];
    // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM, DRIVE_RAMDISK.
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6) {
        return Err(bad.into());
    }
    let mut current = PathBuf::from(OsString::from_wide(&root[..3]));
    for item in parts {
        let Component::Normal(part) = item else {
            return Err(bad.into());
        };
        if part.encode_wide().any(|c| c == 0 || c == 58) {
            return Err(bad.into());
        }
        current.push(part);
        if creating && current == full {
            break;
        }
        let meta = fs::symlink_metadata(&current).map_err(|e| e.to_string())?;
        if is_link(&meta) {
            return Err("Select a direct path without junctions or links".into());
        }
    }
    Ok(full)
}

fn files(path: &Path) -> Result<Vec<Vec<u16>>, String> {
    let mut pending = vec![local_path(path, false)?];
    let mut paths = Vec::new();
    let mut visited = 1;
    while let Some(path) = pending.pop() {
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if is_link(&meta) {
            continue;
        }
        if meta.is_file() {
            let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
            if name.len() > MAX_PATH as usize {
                return Err("Not available for long paths in this folder".into());
            }
            paths.push(name);
        } else if meta.is_dir() {
            for item in fs::read_dir(path).map_err(|e| e.to_string())? {
                visited += 1;
                if visited > 10_000 {
                    return Err("Over 10,000 entries. Choose a smaller folder".into());
                }
                pending.push(item.map_err(|e| e.to_string())?.path());
            }
        }
    }
    Ok(paths)
}

struct Session(u32);

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            RmEndSession(self.0);
        }
    }
}

impl Session {
    fn start() -> Result<Self, String> {
        let mut id = 0;
        let mut key = [0; CCH_RM_SESSION_KEY as usize + 1];
        let result = unsafe { RmStartSession(&mut id, 0, key.as_mut_ptr()) };
        if result != ERROR_SUCCESS {
            return Err(win_error(result));
        }
        Ok(Self(id))
    }

    fn register(&self, files: &[Vec<u16>]) -> Result<(), String> {
        for batch in files.chunks(256) {
            let names: Vec<_> = batch.iter().map(|s| s.as_ptr()).collect();
            let result = unsafe {
                RmRegisterResources(
                    self.0,
                    names.len() as u32,
                    names.as_ptr(),
                    0,
                    null(),
                    0,
                    null(),
                )
            };
            if result != ERROR_SUCCESS {
                return Err(win_error(result));
            }
        }
        Ok(())
    }

    fn list(&self) -> Result<Vec<RM_PROCESS_INFO>, String> {
        let mut result = vec![RM_PROCESS_INFO::default(); 8];
        // The set can grow between listing and resizing.
        for _ in 0..6 {
            let (mut needed, mut actual, mut reasons) = (0, result.len() as u32, 0);
            let code = unsafe {
                RmGetList(
                    self.0,
                    &mut needed,
                    &mut actual,
                    result.as_mut_ptr(),
                    &mut reasons,
                )
            };
            match code {
                ERROR_SUCCESS => {
                    result.truncate(actual as usize);
                    return Ok(result);
                }
                ERROR_MORE_DATA => result.resize(needed as usize, RM_PROCESS_INFO::default()),
                other => return Err(win_error(other)),
            }
        }
        Err("File holders changed during the scan. Try again".into())
    }
}

/// Restart Manager reports applications using files. Directory-only handles
/// and files beyond junctions are outside its scope.
pub fn holders(path: &Path) -> Result<Vec<(Key, String)>, String> {
    let paths = files(path)?;
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let session = Session::start()?;
    session.register(&paths)?;
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for row in session.list()? {
        let key = Key {
            pid: row.Process.dwProcessId,
            birth: ticks(row.Process.ProcessStartTime),
        };
        if !seen.insert(key) {
            continue;
        }
        let mut name = string(&row.strAppName);
        if name.is_empty() {
            name = string(&row.strServiceShortName);
        }
        if name.is_empty() {
            name = format!("PID {}", key.pid);
        }
        found.push((key, name));
    }
    found.sort_by_key(|(key, _)| key.pid);
    Ok(found)
}

struct CloseRequest {
    pid: u32,
    sent: bool,
    error: Option<i32>,
}

unsafe extern "system" fn close_window(hwnd: HWND, data: LPARAM) -> i32 {
    // EnumWindows calls this synchronously with the caller's live request.
    unsafe {
        let request = &mut *(data as *mut CloseRequest);
        let mut pid = 0;
        if IsWindowVisible(hwnd) != 0
            && GetWindow(hwnd, GW_OWNER).is_null()
            && GetWindowThreadProcessId(hwnd, &mut pid) != 0
            && pid == request.pid
        {
            if PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0 {
                request.sent = true;
            } else {
                request.error = Some(GetLastError() as i32);
            }
        }
    }
    1
}

/// Call only after confirming which application will receive WM_CLOSE.
/// Keep the process handle alive across enumeration. Re-scan for actual release.
pub fn request_close(key: Key) -> Result<(), String> {
    let _target = super::actions::checked(key, 0)?;
    let mut request = CloseRequest {
        pid: key.pid,
        sent: false,
        error: None,
    };
    if unsafe { EnumWindows(Some(close_window), (&raw mut request) as LPARAM) } == 0 {
        return Err(io::Error::last_os_error().to_string());
    }
    if let Some(error) = request.error {
        return Err(io::Error::from_raw_os_error(error).to_string());
    }
    if !request.sent {
        return Err("No visible application window found".into());
    }
    Ok(())
}

fn field(value: &str) -> String {
    // Quoting alone leaves spreadsheet formula prefixes active.
    let visible =
        value.trim_start_matches(|c: char| c.is_whitespace() || c.is_control() || c == '\u{feff}');
    let guard = if visible.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        || value.starts_with(['\t', '\r', '\n'])
    {
        "'"
    } else {
        ""
    };
    format!("\"{guard}{}\"", value.replace('"', "\"\""))
}

fn write_csv(mut file: impl Write, s: &Sample) -> io::Result<()> {
    let names: HashMap<_, _> = s
        .processes
        .iter()
        .map(|p| (p.key.pid, p.name.as_str()))
        .collect();
    write!(
        file,
        "\u{feff}Process,PID,Protocol,Local address,Local port,Remote endpoint,State\r\n"
    )?;
    for p in &s.ports {
        write!(
            file,
            "{},{},{},{},{},{},{}\r\n",
            field(names.get(&p.pid).copied().unwrap_or("")),
            p.pid,
            field(&p.protocol),
            field(&p.address),
            p.number,
            field(&p.remote),
            field(&p.state),
        )?;
    }
    file.flush()
}

/// Save a snapshot, leaving any existing destination untouched.
pub fn export(path: &Path, s: &Sample) -> Result<(), String> {
    let full = local_path(path, true)?;
    if !full
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
    {
        return Err("Choose a .csv filename".into());
    }
    let file = File::create_new(full).map_err(|e| e.to_string())?;
    write_csv(io::BufWriter::new(file), s).map_err(|e| e.to_string())
}

/// Invoke only on explicit confirmation. No shell, PATH search or elevation.
pub fn flush_dns() -> Result<(), String> {
    let mut dir = [0u16; MAX_PATH as usize + 1];
    let n = unsafe { GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as u32) } as usize;
    if n == 0 || n >= dir.len() {
        return Err("Windows system directory not available".into());
    }
    let exe = PathBuf::from(OsString::from_wide(&dir[..n])).join("ipconfig.exe");
    let output = Command::new(exe)
        .arg("/flushdns")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Windows could not flush the DNS cache".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_preserves_quoted_names_and_guards_formulas() {
        assert_eq!(field("A, \"test\""), "\"A, \"\"test\"\"\"");
        for name in ["=A1", " +1", "\t@x", "-1", "＝A1", "\rA", "\u{feff}=A1"] {
            assert!(field(name).starts_with("\"'"));
        }
        let mut s = Sample::default();
        s.processes.push(Process {
            name: "δ, β.exe".into(),
            key: Key { pid: 82, birth: 1 },
            ..Default::default()
        });
        s.ports.push(Port {
            pid: 82,
            protocol: "TCP".into(),
            address: "::1".into(),
            number: 443,
            state: "Listen".into(),
            ..Default::default()
        });
        let mut data = vec![];
        write_csv(&mut data, &s).unwrap();
        assert!(
            String::from_utf8(data)
                .unwrap()
                .ends_with("\"δ, β.exe\",82,\"TCP\",\"::1\",443,\"\",\"Listen\"\r\n")
        );
    }

    #[test]
    fn export_refuses_overwrite_and_scan_descends_into_subfolders() {
        let root = std::env::current_dir()
            .unwrap()
            .join(format!(".pulse-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let sub = root.join("sub");
        fs::create_dir(&sub).unwrap();
        let csv = sub.join("ports.csv");
        export(&csv, &Sample::default()).unwrap();
        let before = fs::read(&csv).unwrap();
        assert!(!before.is_empty());
        assert!(export(&csv, &Sample::default()).is_err());
        assert_eq!(before, fs::read(&csv).unwrap());
        let paths = files(&root).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(paths, files(&csv).unwrap());
        fs::remove_file(csv).unwrap();
        fs::remove_dir(sub).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
