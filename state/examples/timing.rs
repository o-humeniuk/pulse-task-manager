//! Sample developer workloads for 15 seconds without logging individual names or PIDs.
use state::diagnostics::Trends;
use std::{
    thread,
    time::{Duration, Instant},
};
use telemetry::Sampler;

fn show(raw: Option<f64>, unit: &str) -> String {
    raw.map_or_else(|| "Not available".into(), |v| format!("{v:.2}{unit}"))
}
fn sum(values: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    values.flatten().reduce(|a, b| a + b)
}
fn main() {
    let mut sampler = Sampler::default();
    let mut trends = Trends::default();
    let mut timings = Vec::new();
    for index in 1..=15 {
        let start = Instant::now();
        let current = sampler.read();
        trends.record(&current);
        let report = trends.report(&current, 15);
        timings.push(start.elapsed().as_micros());
        if index < 15 {
            thread::sleep(Duration::from_secs(1).saturating_sub(start.elapsed()));
            continue;
        }
        timings.sort_unstable();
        println!(
            "Sampling and analysis over 15 readings took {} µs median and {} µs max",
            timings[7], timings[14]
        );
        println!("{}\n{}", report.heading, report.suggestion);
        let p = current.pressure;
        println!(
            "Current CPU {} | RAM {} | queue {} | disk {} | commit {} | pages in {}",
            show(current.cpu, "%"),
            show(state::usage(&current), "%"),
            show(p.queue, ""),
            show(p.latency, " ms"),
            show(p.commit, "%"),
            show(p.pages, "/s")
        );
        println!("Readable totals by executable family");
        for kind in [
            "WSL",
            "VM",
            "Containers",
            "Editor",
            "Build",
            "Runtime",
            "Database",
            "Shell",
        ] {
            let group: Vec<_> = report
                .rows
                .iter()
                .filter(|row| row.kind == Some(kind))
                .collect();
            if group.is_empty() {
                continue;
            }
            let avg = sum(group.iter().map(|row| row.avg));
            let mem = sum(group.iter().map(|row| row.mem));
            let growth = sum(group.iter().map(|row| row.growth));
            println!(
                "{kind:<12} {:>3} processes | CPU avg {:>14} | RAM {:>14} | RAM change {:>14}",
                group.len(),
                show(avg, "%"),
                show(mem.map(|v| v / state::MIB), " MiB"),
                show(growth.map(|v| v / state::MIB), " MiB")
            );
        }
    }
}
