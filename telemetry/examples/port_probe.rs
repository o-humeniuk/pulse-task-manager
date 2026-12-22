//! Own both sides of the test. Never accept a target PID or port as an argument.
use std::{
    io::{BufRead, BufReader},
    net::{TcpListener, UdpSocket},
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    thread,
    time::Duration,
};
use telemetry::{
    Sampler,
    endpoint::{Stop, stop_owner},
    wide,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
struct Fixture(Child);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn child() {
    let tcp = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let udp = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("Pulse port test").as_ptr(),
            WS_VISIBLE | WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            300,
            120,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!hwnd.is_null());
        println!(
            "{} {}",
            tcp.local_addr().unwrap().port(),
            udp.local_addr().unwrap().port()
        );
        let mut msg = MSG::default();
        SetTimer(hwnd, 1, 20000, None);
        while IsWindow(hwnd) != 0 && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--fixture") {
        return child();
    }
    let mut sampler = Sampler::default();
    for (proto, mode) in [("TCP", Stop::Close), ("UDP", Stop::End)] {
        let mut f = Fixture(
            Command::new(std::env::current_exe().unwrap())
                .arg("--fixture")
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut line = String::new();
        BufReader::new(f.0.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let ports: Vec<u16> = line
            .split_whitespace()
            .map(|p| p.parse().unwrap())
            .collect();
        assert_eq!(ports.len(), 2);
        let port = ports[usize::from(proto == "UDP")];
        let s = sampler.read();
        let key = s
            .processes
            .iter()
            .find(|p| p.key.pid == f.0.id())
            .unwrap()
            .key;
        let row = s
            .ports
            .iter()
            .find(|p| {
                p.protocol == proto
                    && p.number == port
                    && p.address == "127.0.0.1"
                    && p.pid == key.pid
            })
            .unwrap();
        let mut stale = row.clone();
        stale.number = 0;
        assert!(stop_owner(&stale, key, mode).is_err());
        assert!(f.0.try_wait().unwrap().is_none());
        stop_owner(row, key, mode).expect("stop disposable port owner");
        for _ in 0..30 {
            if f.0.try_wait().unwrap().is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert!(f.0.try_wait().unwrap().is_some());
        let _tcp = TcpListener::bind(("127.0.0.1", ports[0])).expect("TCP rebind");
        let _udp = UdpSocket::bind(("127.0.0.1", ports[1])).expect("UDP rebind");
        println!("{proto} stale request refused, disposable app stopped, both ports rebound");
    }
}
