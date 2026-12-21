//! Local, interactive Windows validation: cargo run -p telemetry --example validate
use std::{
    hint::black_box,
    net::{Ipv4Addr, TcpListener},
    process::{self, Child, Command},
    thread,
    time::{Duration, Instant},
};
use telemetry::{Action, Key, Process, Sample, Sampler, apply, inspect};
use windows_sys::Win32::System::Threading::GetActiveProcessorCount;

struct Reference {
    pid: u32,
    working_set: f64,
    cpu_ticks: u64,
    port: u16,
    owner: u32,
}

fn reference(pid: u32, port: u16) -> Reference {
    // Only numeric arguments from this process and its live listener enter the script.
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
        $p = Get-Process -Id {pid}
        $p.Id
        $p.WorkingSet64
        $p.TotalProcessorTime.Ticks
        $t = @(Get-NetTCPConnection -State Listen -LocalAddress 127.0.0.1 -LocalPort {port} -OwningProcess {pid})
        if ($t.Count -ne 1) {{ exit 2 }}
        $t[0].LocalPort
        $t[0].OwningProcess"#
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .expect("start Windows PowerShell");
    assert!(output.status.success(), "Windows reference query failed");
    let data = String::from_utf8(output.stdout).expect("numeric output");
    let mut fields = data.split_whitespace();
    let mut next = || fields.next().expect("missing reference value");
    let result = Reference {
        pid: next().parse().expect("PID"),
        working_set: next().parse().expect("working set"),
        cpu_ticks: next().parse().expect("CPU ticks"),
        port: next().parse().expect("port"),
        owner: next().parse().expect("listener owner"),
    };
    assert!(fields.next().is_none());
    result
}

fn row(sample: &Sample, pid: u32) -> &Process {
    sample
        .processes
        .iter()
        .find(|p| p.key.pid == pid)
        .expect("missing test process")
}

fn compare(sample: &Sample, reference: &Reference, port: u16) {
    let pid = process::id();
    let own = row(sample, pid);
    assert_eq!(own.key.pid, reference.pid);
    assert!(own.key.birth > 0);
    // Allow 5% for allocation and paging between the two independent reads.
    let ram = own.memory.expect("working set unavailable");
    let error = (ram - reference.working_set).abs() / reference.working_set;
    assert!(error <= 0.05, "working set error {:.2}%", error * 100.);
    assert_eq!((reference.owner, reference.port), (pid, port));
    let mut ports = sample.ports.iter().filter(|p| {
        p.pid == pid && p.number == port && p.address == "127.0.0.1" && p.protocol == "TCP"
    });
    assert_eq!(ports.next().expect("missing test listener").state, "Listen");
    assert!(ports.next().is_none());
    println!(
        "PID and listener match, working set error {:.2}%",
        error * 100.
    );
}

struct Disposable(Child);

impl Drop for Disposable {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn exercise_actions(sampler: &mut Sampler) {
    let mut child = Disposable(
        Command::new(std::env::current_exe().expect("test executable"))
            .arg("--disposable")
            .spawn()
            .expect("spawn test child"),
    );
    thread::sleep(Duration::from_millis(250));
    let sample = sampler.read();
    let target = row(&sample, child.0.id());
    assert_eq!(target.parent, process::id());
    let key = target.key;
    assert!(key.birth > 0);
    let details = inspect(key);
    assert!(!details.threads.is_empty() && !details.modules.is_empty());
    let stale = Key {
        birth: key.birth + 1,
        ..key
    };
    assert!(apply(&[stale], Action::End).is_err());
    assert!(child.0.try_wait().expect("check test child").is_none());
    apply(&[key], Action::End).expect("end test child");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.0.try_wait().expect("check termination") {
            assert_eq!(status.code(), Some(1));
            break;
        }
        assert!(Instant::now() < deadline, "test child still running");
        thread::sleep(Duration::from_millis(20));
    }
    println!("Inspector, stale identity rejection and child termination passed");
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--disposable") {
        thread::sleep(Duration::from_secs(30));
        return;
    }
    let pid = process::id();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind test listener");
    let port = listener.local_addr().expect("bound address").port();
    // Keep a resident allocation so sampler bookkeeping is small relative to the test.
    let buffer = vec![1_u8; 32 * 1024 * 1024];
    black_box(&buffer);
    let mut sampler = Sampler::default();
    drop(sampler.read());
    let start = Instant::now();
    let first = sampler.read();
    let first_midpoint = start + start.elapsed() / 2;
    let before = reference(pid, port);
    compare(&first, &before, port);
    // Deliberately generate a nonzero CPU delta on just this thread.
    let work = Instant::now();
    while work.elapsed() < Duration::from_secs(2) {
        std::hint::spin_loop();
    }
    let after = reference(pid, port);
    let finish = Instant::now();
    let last = sampler.read();
    let last_midpoint = finish + finish.elapsed() / 2;
    compare(&last, &after, port);
    assert_eq!(row(&first, pid).key, row(&last, pid).key);
    let cpu = row(&last, pid).cpu.expect("CPU percentage unavailable");
    let elapsed = (last_midpoint - first_midpoint).as_secs_f64();
    // Windows GetSystemTimes covers the calling processor group. This single-threaded
    // probe runs in the default group on ordinary desktop PCs.
    let logical = unsafe { GetActiveProcessorCount(0) };
    assert!(logical > 0);
    let measured = cpu / 100. * elapsed * f64::from(logical);
    let expected = (after.cpu_ticks - before.cpu_ticks) as f64 / 10_000_000.;
    assert!(expected > 0.25, "insufficient CPU time for comparison");
    // Independent sample boundaries include a little extra work and timer rounding.
    let tolerance = 0.08 + expected * 0.05;
    println!("CPU seconds: Pulse {measured:.3}, Windows {expected:.3}, tolerance {tolerance:.3}");
    assert!((measured - expected).abs() <= tolerance);
    black_box(&buffer);
    drop(listener);
    exercise_actions(&mut sampler);
}
