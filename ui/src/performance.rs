use super::*;
use telemetry::history::{overview, uptime_seconds};

#[derive(Clone, Copy)]
enum Unit {
    Percent,
    Memory,
    Rate,
    Temp,
}
impl Unit {
    fn format(self, v: f64) -> String {
        match self {
            Self::Percent => percent(Some(v)),
            Self::Memory => bytes(Some(v), false),
            Self::Rate => bytes(Some(v), true),
            Self::Temp => format!("{v:.1} °C"),
        }
    }
}

const MAIN: [(&str, Unit); 8] = [
    ("CPU", Unit::Percent),
    ("Kernel time", Unit::Percent),
    ("Memory in use", Unit::Memory),
    ("Disk activity", Unit::Rate),
    ("Network traffic", Unit::Rate),
    ("GPU", Unit::Percent),
    ("Dedicated VRAM", Unit::Memory),
    ("Warmest thermal zone", Unit::Temp),
];
#[derive(Clone, Copy)]
enum Graph<'a> {
    Summary(usize),
    Core(usize),
    Disk(&'a str),
    Network(&'a str),
    Zone(&'a str),
}
impl Graph<'_> {
    fn label(self) -> (String, Unit) {
        match self {
            Self::Summary(i) => (MAIN[i].0.to_string(), MAIN[i].1),
            Self::Core(i) => (format!("Logical CPU {i}"), Unit::Percent),
            Self::Disk(n) => (format!("Disk {n}"), Unit::Rate),
            Self::Network(n) => (format!("Network · {n}"), Unit::Rate),
            Self::Zone(n) => (format!("Thermal zone · {n}"), Unit::Temp),
        }
    }
    fn value(self, s: &Sample) -> Option<f64> {
        let lookup =
            |items: &[(String, f64)], n: &str| items.iter().find(|p| p.0 == n).map(|p| p.1);
        match self {
            Self::Summary(i) => overview(s)[i],
            Self::Core(i) => s.cores.get(i).copied(),
            Self::Disk(n) => lookup(&s.disks, n),
            Self::Network(n) => lookup(&s.adapters, n),
            Self::Zone(n) => lookup(&s.temps, n),
        }
    }
}

fn age(i: usize, range: usize) -> String {
    match range {
        0 if i == 0 => "Now".to_owned(),
        0 => format!("{i} s ago"),
        1 => format!("{}h {:02}m ago", i / 10, (i % 10) * 6),
        _ => format!("{}d {:02}h ago", i / 24, i % 24),
    }
}

impl App {
    pub(super) fn performance(&mut self, p: &mut Paint, x: f32, w: f32) {
        let c = p.c;
        p.fill([x, 80., 235., 36.], 9., c.panel, true);
        for (i, label) in ["Live 60s", "24 hours", "10 days"].iter().enumerate() {
            self.btn(
                p,
                Hit::Range(i),
                [x + 3. + i as f32 * 77., 83., 75., 30.],
                label,
                self.range == i,
            );
        }
        let uptime = if self.demo {
            "Demo".to_string()
        } else {
            let t = uptime_seconds();
            format!(
                "Uptime  {}d {:02}h {:02}m",
                t / 86400,
                t / 3600 % 24,
                t / 60 % 60
            )
        };
        p.num(&uptime, [x + w - 196., 80., 196., 36.], 14, c.fg);
        let status = if self.demo {
            "Demo · history disabled"
        } else if !self.archive.saving() {
            "History in memory only"
        } else {
            [
                "Local history · 1 min averages",
                "6 min averages · last day",
                "Hourly averages · last 10 days",
            ][self.range]
        };
        p.label(
            status,
            [x + 253., 80., w - 454., 36.],
            13,
            if !self.demo && !self.archive.saving() {
                c.warn
            } else {
                c.sub
            },
        );

        let mut graphs: Vec<_> = (0..MAIN.len()).map(Graph::Summary).collect();
        if self.range == 0 {
            graphs.extend(self.s.temps.iter().map(|v| Graph::Zone(&v.0)));
            graphs.extend(self.s.disks.iter().map(|v| Graph::Disk(&v.0)));
            graphs.extend(self.s.adapters.iter().map(|v| Graph::Network(&v.0)));
            graphs.extend((0..self.s.cores.len()).map(Graph::Core));
        }
        let cols = if w >= 1400. { 4 } else { 2 };
        let rows = graphs.len().div_ceil(cols);
        let available = p.h - 165.;
        let count = ((available / 128.) as usize).clamp(1, rows);
        self.scroll_max = rows - count;
        self.view.offset = self.view.offset.min(self.scroll_max);
        let pitch = available / count as f32;
        let width = (w + 12.) / cols as f32;
        let start = self.view.offset * cols;
        for (j, g) in graphs.iter().skip(start).take(count * cols).enumerate() {
            let a = x + (j % cols) as f32 * width;
            let b = 130. + (j / cols) as f32 * pitch;
            self.graph(p, [a, b, width - 12., pitch - 12.], *g);
        }
        let hint = if self.range == 0 {
            "Hover to inspect   ·   Scroll for sensors, devices and logical CPUs"
        } else {
            "Hover to inspect   ·   Gaps mark periods without recorded samples"
        };
        p.label(hint, [x, p.h - 36., w - 140., 24.], 12, c.sub);
        p.num(
            &format!(
                "{}–{} of {}",
                start + 1,
                (start + cols * count).min(graphs.len()),
                graphs.len()
            ),
            [x + w - 136., p.h - 36., 136., 24.],
            13,
            c.sub,
        );
    }

    fn graph(&self, p: &mut Paint, r: Rect, g: Graph<'_>) {
        let [x, y, w, h] = r;
        let c = p.c;
        p.fill(r, 11., c.panel, true);
        let (title, unit) = g.label();
        p.label(&title, [x + 16., y + 5., w - 155., 33.], -14, c.fg);
        let live;
        let values: &[Option<f64>] = if let Graph::Summary(i) = g
            && self.range > 0
        {
            &self.archive.series(self.range == 2)[i]
        } else {
            live = self
                .hist
                .0
                .iter()
                .skip(self.hist.0.len().saturating_sub(59))
                .chain(std::iter::once(&self.s))
                .map(|s| g.value(s))
                .collect::<Vec<_>>();
            &live
        };
        let Some(peak) = values.iter().flatten().copied().reduce(f64::max) else {
            p.center(
                if self.range > 0 {
                    "No recorded samples"
                } else {
                    "Not available"
                },
                [x + 10., y + 34., w - 20., h - 42.],
                14,
                c.sub,
            );
            return;
        };
        let lo = values.iter().flatten().copied().fold(0., f64::min);
        let hi = match unit {
            Unit::Percent => 100.,
            Unit::Memory if matches!(g, Graph::Summary(2)) => self.s.total.max(peak),
            Unit::Temp => 100f64.max(peak),
            _ => peak.max(1.),
        };
        let slots = if self.range == 0 { 60 } else { values.len() };
        let a = x + 16.;
        let b = y + 43.;
        let width = w - 32.;
        let height = h - 73.;
        let x_at = |i: usize| a + (slots - values.len() + i) as f32 * width / (slots - 1) as f32;
        let y_at = |v: f64| b + height * (1. - ((v - lo) / (hi - lo).max(1.)).clamp(0., 1.) as f32);
        let hover = inside([a, b, width, height], self.mouse);
        let cursor = if hover {
            ((self.mouse.0 - a) / width * (slots - 1) as f32).round() as usize
        } else {
            slots - 1
        };
        let v = cursor
            .checked_sub(slots - values.len())
            .and_then(|i| values.get(i))
            .copied()
            .flatten();
        let reading = if let Some(v) = v {
            unit.format(v)
        } else if hover || self.range == 0 {
            "—".to_owned()
        } else {
            format!("Peak {}", unit.format(peak))
        };
        p.num(&reading, [x + w - 136., y + 5., 120., 33.], 15, c.fg);
        for i in 0..=2 {
            let y = b + i as f32 * height / 2.;
            p.line((a, y), (a + width, y), c.edge, 0.8)
        }
        let mut previous = None;
        for (i, value) in values.iter().enumerate() {
            let point = value.map(|v| (x_at(i), y_at(v)));
            if let Some(pt) = point {
                if let Some(prev) = previous {
                    p.line(prev, pt, c.fg, 1.55)
                } else {
                    p.fill([pt.0 - 1.6, pt.1 - 1.6, 3.2, 3.2], 1.6, c.fg, false)
                }
            }
            previous = point;
        }
        if hover {
            let guide = a + cursor as f32 * width / (slots - 1) as f32;
            p.line((guide, b), (guide, b + height), c.sub, 1.);
            if let Some(v) = v {
                p.fill([guide - 3., y_at(v) - 3., 6., 6.], 3., c.fg, false)
            }
        }
        let note = if hover {
            age(slots - 1 - cursor, self.range)
        } else {
            ["60 s", "24 h", "10 d"][self.range].to_owned()
        };
        p.label(
            &format!("{} – {}", unit.format(lo), unit.format(hi)),
            [a, y + h - 26., width - 115., 21.],
            12,
            c.sub,
        );
        p.num(&note, [a + width - 111., y + h - 26., 111., 21.], 12, c.sub);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_devices_follow_counter_reordering() {
        let s = Sample {
            adapters: vec![("a".into(), 3.), ("b".into(), 1.)],
            ..Default::default()
        };
        assert_eq!(Graph::Network("b").value(&s), Some(1.));
        assert_eq!(Graph::Network("gone").value(&s), None);
    }
}
