//! A short local check with no individual process names or identifiers in its output.
use state::diagnostics::Trends;
use std::{
    thread,
    time::{Duration, Instant},
};
use telemetry::Sampler;
fn main() {
    let mut sm = Sampler::default();
    let mut t = Trends::default();
    let mut times = Vec::new();
    for i in 0..15 {
        let start = Instant::now();
        let s = sm.read();
        t.record(&s);
        let r = t.report(&s, 15);
        times.push(start.elapsed().as_micros());
        if i == 14 {
            times.sort_unstable();
            println!(
                "15 samples: median {} µs / max {} µs for sampling and report",
                times[7], times[14]
            );
            println!("{}", r.heading);
            println!(
                "CPU {:.1?}%, RAM {:.1?}%, queue {:.0?}, disk {:.2?} ms, commit {:.1?}%, pages {:.1?}/s",
                s.cpu,
                state::usage(&s),
                s.pressure.queue,
                s.pressure.latency,
                s.pressure.commit,
                s.pressure.pages
            );
            for kind in [
                "WSL",
                "VM",
                "Containers",
                "Editor",
                "Build",
                "Runtime",
                "Database",
            ] {
                let group: Vec<_> = r.rows.iter().filter(|row| row.kind == Some(kind)).collect();
                if !group.is_empty() {
                    let avg: Vec<_> = group.iter().filter_map(|row| row.avg).collect();
                    let mem: Vec<_> = group.iter().filter_map(|row| row.mem).collect();
                    println!(
                        "{kind}: {} matches, readable CPU {:.2?}%, RAM {:.0?} MiB",
                        group.len(),
                        (!avg.is_empty()).then(|| avg.iter().sum::<f64>()),
                        (!mem.is_empty()).then(|| mem.iter().sum::<f64>() / state::MIB)
                    )
                }
            }
        } else {
            thread::sleep(Duration::from_secs(1).saturating_sub(start.elapsed()));
        }
    }
}
