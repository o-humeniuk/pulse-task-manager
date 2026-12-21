use state::diagnostics::{Report, Suspect, Trends};
use telemetry::{Key, Sample, pressure::Pressure};

fn report_for(samples: &[Sample]) -> Report {
    let mut trends = Trends::default();
    for sample in samples {
        trends.record(sample);
    }
    trends.report(samples.last().unwrap(), 15)
}
fn baseline() -> Sample {
    Sample {
        total: 100.,
        used: 40.,
        cpu: Some(25.),
        ..Default::default()
    }
}
#[test]
fn sustained_pressure_requires_warmup_and_half_the_window() {
    let mut data = vec![
        Sample {
            cpu: Some(85.),
            ..baseline()
        };
        4
    ];
    assert!(!report_for(&data).warn);
    data.extend(vec![baseline(); 4]);
    assert_eq!(report_for(&data).heading, "Sustained CPU load");
    data.push(baseline());
    assert!(!report_for(&data).warn);
}
#[test]
fn paging_requires_both_high_ram_and_hard_fault_reads() {
    let mut s = Sample {
        pressure: Pressure {
            pages: Some(111.),
            ..Default::default()
        },
        ..baseline()
    };
    assert!(!report_for(&vec![s.clone(); 5]).warn);
    s.used = 91.;
    assert_eq!(
        report_for(&vec![s.clone(); 5]).heading,
        "Paging under memory pressure"
    );
    s.pressure.pages = None;
    assert_eq!(report_for(&vec![s; 5]).heading, "Low available RAM");
}
#[test]
fn disk_latency_and_activity_have_to_coincide() {
    let mut s = baseline();
    s.pressure.latency = Some(150.);
    assert!(!report_for(&vec![s.clone(); 8]).warn);
    s.pressure.busy = Some(75.);
    assert_eq!(report_for(&vec![s; 8]).heading, "Slow disk transfers");
}
#[test]
fn missing_samples_do_not_create_measurements() {
    let data = vec![Sample::default(); 15];
    let r = report_for(&data);
    assert_eq!(r.heading, "Not available");
    assert!(!r.warn);
}
#[test]
fn sort_keeps_unknown_last_in_both_directions() {
    let item = |pid, avg| Suspect {
        key: Key { pid, birth: 1 },
        avg,
        ..Default::default()
    };
    let mut r = Report {
        rows: vec![item(1, None), item(2, Some(1.)), item(3, Some(2.))],
        ..Default::default()
    };
    for (desc, expected) in [(true, [3, 2, 1]), (false, [2, 3, 1])] {
        r.sort(1, desc);
        assert_eq!(
            r.rows.iter().map(|row| row.key.pid).collect::<Vec<_>>(),
            expected
        );
    }
}
