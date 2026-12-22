//! Only enumerate currently running WSL distributions when requested.
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, process::Command};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
const UNAVAILABLE: &str = "Not available. Windows could not list running distributions.";
fn decode(bytes: &[u8]) -> Result<Vec<String>, String> {
    let text = if bytes.starts_with(&[255, 254]) || bytes.contains(&0) {
        let (pairs, rest) = bytes.as_chunks::<2>();
        if !rest.is_empty() {
            return Err(UNAVAILABLE.into());
        }
        String::from_utf16(
            &pairs
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect::<Vec<_>>(),
        )
        .map_err(|_| UNAVAILABLE)?
    } else {
        std::str::from_utf8(bytes)
            .map_err(|_| UNAVAILABLE)?
            .to_string()
    };
    let mut rows = Vec::new();
    for line in text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if line.len() > 128
            || rows.len() >= 256
            || line
                .chars()
                .any(|c| c.is_control() || matches!(c, '\\' | '/' | ':' | '<' | '>'))
        {
            return Err(UNAVAILABLE.into());
        }
        rows.push(line.to_owned())
    }
    Ok(rows)
}
pub fn running() -> Result<Vec<String>, String> {
    let mut dir = [0u16; 512];
    let n = unsafe { GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as u32) } as usize;
    if n == 0 || n >= dir.len() {
        return Err(UNAVAILABLE.into());
    }
    let root = PathBuf::from(OsString::from_wide(&dir[..n]));
    let cli = root.join("wsl.exe");
    if !cli.is_file() {
        return Err(UNAVAILABLE.into());
    }
    let bytes = super::docker::run_local(Command::new(cli).current_dir(root).args([
        "--list",
        "--running",
        "--quiet",
    ]))
    .map_err(|_| UNAVAILABLE)?;
    decode(&bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        let text = "Ubuntu-24.04\r\nDebian\r\n";
        let utf16: Vec<_> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&utf16).unwrap(), ["Ubuntu-24.04", "Debian"]);
        assert_eq!(decode(text.as_bytes()), decode(&utf16));
        assert!(decode(&[0, 1, 3]).is_err());
        assert!(decode(b"").unwrap().is_empty())
    }
}
