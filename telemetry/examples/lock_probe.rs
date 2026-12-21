//! Exercise a real close request against a disposable window and a private file.
use std::{
    env,
    fs::{self, File},
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use telemetry::{
    locks::{holders, request_close},
    wide,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
fn main() {
    if let Some(path) = env::args_os().nth(1) {
        return fixture(path);
    }
    let root = env::current_dir()
        .unwrap()
        .join(format!(".pulse-lock-test-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("fixture.tmp");
    let file = File::create_new(&path).unwrap();
    drop(file);
    let mut proc = std::process::Command::new(env::current_exe().unwrap())
        .arg(&path)
        .spawn()
        .unwrap();
    let test = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let start = Instant::now();
        let key = loop {
            if let Some((key, _)) = holders(&path)
                .unwrap()
                .into_iter()
                .find(|(k, _)| k.pid == proc.id())
            {
                break key;
            }
            assert!(
                start.elapsed() < Duration::from_secs(12),
                "holder not found"
            );
            thread::sleep(Duration::from_millis(200));
        };
        assert!(holders(&root).unwrap().iter().any(|v| v.0 == key));
        request_close(key).unwrap();
        let start = Instant::now();
        while proc.try_wait().unwrap().is_none() {
            assert!(start.elapsed() < Duration::from_secs(8));
            thread::sleep(Duration::from_millis(100));
        }
        assert!(!holders(&path).unwrap().iter().any(|v| v.0 == key));
    }));
    let _ = proc.kill();
    let _ = proc.wait();
    fs::remove_file(&path).unwrap();
    fs::remove_dir(root).unwrap();
    if let Err(err) = test {
        std::panic::resume_unwind(err)
    }
    println!("File and folder holder identified; confirmed close request released test file.");
}
fn fixture(path: std::ffi::OsString) {
    let _file = File::open(path).unwrap();
    unsafe {
        let h = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("Pulse lock test").as_ptr(),
            WS_VISIBLE | WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            320,
            130,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!h.is_null());
        let mut m = MSG::default();
        while IsWindow(h) != 0 && GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
