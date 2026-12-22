use super::*;
use state::diagnostics::{Report, Trends};
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Control {
    Tab(usize),
    Window(usize),
    Freeze,
    Sort(usize),
    ShowMore,
    Ports(Key),
}
pub(super) struct Diagnostics {
    trends: Trends,
    report: Report,
    tab: usize,
    span: usize,
    paused: bool,
    show_more: bool,
    col: usize,
    descending: bool,
}
impl Default for Diagnostics {
    fn default() -> Self {
        Self {
            trends: Trends::default(),
            report: Report::default(),
            tab: 0,
            span: 15,
            paused: false,
            show_more: false,
            col: 1,
            descending: true,
        }
    }
}
impl Diagnostics {
    pub(super) fn series(&self, key: Key, i: usize) -> Vec<Option<f64>> {
        self.trends.series(key, i)
    }
    pub(super) fn record(&mut self, s: &Sample, active: bool) {
        self.trends.record(s);
        if active {
            self.update(s)
        }
    }
    pub(super) fn update(&mut self, s: &Sample) {
        if self.paused {
            return;
        }
        self.report = self.trends.report(s, self.span);
        self.report.sort(self.col, self.descending);
    }
}
fn number(v: Option<f64>) -> String {
    v.map(|x| format!("{x:.0}")).unwrap_or("—".into())
}
fn growth(v: Option<f64>) -> String {
    match v {
        Some(x) if x > 0. => format!("+{}", bytes(Some(x), false)),
        Some(x) if x < 0. => format!("−{}", bytes(Some(-x), false)),
        _ => bytes(v, false),
    }
}
impl App {
    pub(super) fn control(&mut self, control: Control) {
        let d = &mut self.diag;
        match control {
            Control::ShowMore => d.show_more = !d.show_more,
            Control::Ports(key) => {
                if !self.s.processes.iter().any(|p| p.key == key) {
                    self.show("Process changed. Select a current row.");
                    return;
                }
                self.navigate(2);
                self.tools.port_filter();
                self.view.query = format!("pid:{}", key.pid);
                return;
            }

            Control::Tab(n) => {
                d.tab = n;
                self.view.query.clear();
            }
            Control::Window(n) => {
                d.span = n;
                d.paused = false;
                d.update(&self.s)
            }
            Control::Freeze => {
                d.paused = !d.paused;
                d.update(&self.s);
                return;
            }
            Control::Sort(col) => {
                d.descending = if d.col == col {
                    !d.descending
                } else {
                    col != 0 && col != PID_COLUMN
                };
                d.col = col;
                d.report.sort(col, d.descending)
            }
        }
        self.view.offset = 0;
    }
    pub(super) fn diagnostics(&mut self, p: &mut Paint, x: f32, w: f32) {
        let c = p.c;
        let tab = self.diag.tab;
        for (i, label) in ["Slowdowns", "Dev tools", "Docker", "WSL"]
            .iter()
            .enumerate()
        {
            self.btn(
                p,
                Hit::Diag(Control::Tab(i)),
                [x + 92. * i as f32, 78., 90., 34.],
                label,
                tab == i,
            )
        }
        self.btn(
            p,
            Hit::ToggleDiagnostics,
            [x + 373., 78., 78., 34.],
            "‹ Back",
            false,
        );
        if tab == 3 {
            return self.linux_page(p, x, w);
        }
        if tab == 2 {
            return self.docker_page(p, x, w);
        }
        let frozen = self.diag.paused;
        for (i, n) in [15, 60].into_iter().enumerate() {
            self.btn(
                p,
                Hit::Diag(Control::Window(n)),
                [x + w - 219. + i as f32 * 59., 78., 55., 34.],
                &format!("{n} s"),
                n == self.diag.span,
            )
        }
        self.btn(
            p,
            Hit::Diag(Control::Freeze),
            [x + w - 94., 78., 94., 34.],
            if frozen { "Resume" } else { "Freeze" },
            frozen,
        );
        let r = &self.diag.report;
        let current = r.readings.last().copied().unwrap_or_default();
        let pr = current.local;
        let last = [
            percent(current.cpu),
            percent(current.ram),
            pr.latency
                .map(|v| format!("{v:.1} ms"))
                .unwrap_or("—".into()),
            number(pr.pages),
        ];
        let below = [
            format!("Queue  {}", number(pr.queue)),
            format!("Commit  {}", percent(pr.commit)),
            format!("Busy  {}", percent(pr.busy)),
            format!("Handles  {}", number(pr.handles)),
        ];
        let cw = (w - 30.) / 4.;
        for (i, title) in ["CPU", "Memory", "Disk latency", "Pages in / s"]
            .iter()
            .enumerate()
        {
            let a = x + (cw + 10.) * i as f32;
            p.fill([a, 126., cw, 105.], 11., c.panel, true);
            p.label(title, [a + 14., 132., cw - 24., 24.], -13, c.sub);
            p.num(
                &last[i],
                [
                    a + 11.,
                    154.,
                    (last[i].chars().count() as f32 * 12. + 4.).min(cw - 20.),
                    34.,
                ],
                21,
                c.fg,
            );
            p.label(&below[i], [a + 14., 192., cw - 24., 27.], 12, c.sub);
            let vs: Vec<_> = r
                .readings
                .iter()
                .map(|r| match i {
                    0 => r.cpu,
                    1 => r.ram,
                    2 => r.local.latency,
                    _ => r.local.pages,
                })
                .collect();
            let max = if i <= 1 {
                100.
            } else {
                vs.iter().flatten().copied().fold(1., f64::max)
            };
            if last[i].len() as f32 * 12. + 36. > cw - (cw * 0.39).clamp(54., 110.) {
                continue;
            }
            let mut prev = None;
            let pad = (cw * 0.39).clamp(54., 110.);
            for (j, v) in vs.iter().enumerate() {
                let point = v.map(|y| {
                    (
                        a + cw
                            - 14.
                            - (vs.len() - 1 - j) as f32 * pad / (self.diag.span - 1) as f32,
                        183. - 30. * (y / max).clamp(0., 1.) as f32,
                    )
                });
                if let (Some(a), Some(b)) = (prev, point) {
                    p.line(a, b, c.sub, 1.35)
                }
                prev = point;
            }
        }
        let ink = if r.warn { c.warn } else { c.fg };
        p.label(&r.heading, [x + 2., 241., w - 205., 25.], 16, ink);
        p.num(
            &format!(
                "{}  ·  {} samples",
                if frozen { "Frozen" } else { "Live" },
                r.readings.len()
            ),
            [x + w - 201., 241., 200., 25.],
            13,
            if frozen { c.warn } else { c.sub },
        );
        p.label(&r.suggestion, [x + 2., 268., w - 4., 24.], 13, c.sub);
        let y = 305.;
        let header = 38.;
        let top = y + header;
        let height = if tab == 1 || self.diag.show_more {
            46.
        } else {
            38.
        };
        let n = ((p.h - top - 45.) / height).floor().max(1.) as usize;
        let unit = if w < 860. { 0.93 } else { 1.03 };
        let cols = [
            w - 580. * unit,
            68. * unit,
            84. * unit,
            72. * unit,
            86. * unit,
            96. * unit,
            96. * unit,
            78. * unit,
        ];
        p.fill([x, y, w, p.h - y - 43.], 12., c.panel, true);
        let mut left = x;
        for (i, (title, sort)) in [
            ("Process", 0),
            ("PID", PID_COLUMN),
            ("CPU avg", 1),
            ("Peak", 2),
            ("RAM", 3),
            ("Δ RAM", 4),
            ("I/O avg", 5),
            ("Threads", 6),
        ]
        .into_iter()
        .enumerate()
        {
            self.area(
                p,
                Hit::Diag(Control::Sort(sort)),
                [left + 2., y + 3., cols[i] - 4., header - 6.],
                false,
            );
            let arrow = if self.diag.col != sort {
                ""
            } else if self.diag.descending {
                " ↓"
            } else {
                " ↑"
            };
            let text = format!("{title}{arrow}");
            if i == 0 {
                p.label(&text, [left + 14., y, cols[i] - 18., header], -12, c.sub)
            } else {
                p.num(&text, [left, y, cols[i] - 10., header], 13, c.sub)
            }
            left += cols[i];
        }
        let query = self.view.query.to_lowercase();
        let port = port_pattern(&query);
        let found: Vec<_> = self
            .diag
            .report
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let keep = (self.diag.show_more
                    || r.samples > 0
                    || !r.bindings.is_empty()
                    || !query.is_empty())
                    && (tab == 0 || r.kind.is_some())
                    && (query.is_empty()
                        || port.is_some_and(|q| r.bindings.iter().any(|&v| port_matches(q, v)))
                        || matches(&query, &r.name.to_lowercase())
                        || matches(&query, &r.key.pid.to_string())
                        || r.kind.is_some_and(|k| matches(&query, &k.to_lowercase())));
                keep.then_some(i)
            })
            .collect();
        self.scroll_max = found.len().saturating_sub(n);
        self.view.offset = self.view.offset.min(self.scroll_max);
        self.order = found
            .iter()
            .map(|&i| self.diag.report.rows[i].key)
            .map(|key| (key, vec![key]))
            .collect();
        for (j, &i) in found.iter().skip(self.view.offset).take(n).enumerate() {
            let y = top + j as f32 * height;
            let key = self.diag.report.rows[i].key;
            p.line((x + 1., y), (x + w - 1., y), c.edge, 0.7);
            self.area(
                p,
                Hit::Row(key),
                [x + 4., y + 1., w - 8., height - 2.],
                self.picks.contains(&key),
            );
            let r = &self.diag.report.rows[i];
            let mut label_width = cols[0] - 20.;
            if !r.bindings.is_empty() {
                let port = if r.bindings.len() == 1 {
                    format!(":{}", r.bindings[0])
                } else {
                    format!(":{} +{}", r.bindings[0], r.bindings.len() - 1)
                };
                let width = if r.bindings.len() == 1 { 52. } else { 82. };
                let rect = [
                    x + cols[0] - width - 5.,
                    y + (height - 24.) * 0.5,
                    width,
                    24.,
                ];
                self.hits.push((rect, Hit::Diag(Control::Ports(key))));
                p.fill(
                    rect,
                    5.,
                    if inside(rect, self.mouse) {
                        c.edge
                    } else {
                        c.hover
                    },
                    false,
                );
                p.center(&port, rect, -12, c.fg);
                label_width -= width + 3.;
            }
            let detail = if r.samples == 0 {
                Some("Restricted")
            } else {
                r.kind
            };
            let name_rect = if let Some(detail) = detail.filter(|_| height > 38.) {
                p.label(detail, [x + 14., y + 23., label_width, 19.], 12, c.sub);
                [x + 14., y + 2., label_width, 22.]
            } else {
                [x + 14., y, label_width, height]
            };
            p.label(&r.name, name_rect, 14, c.fg);
            p.num(
                &key.pid.to_string(),
                [x + cols[0], y, cols[1] - 10., height],
                12,
                c.sub,
            );
            let mut a = x + cols[0] + cols[1];
            for (idx, value) in [
                percent(r.avg),
                percent(r.peak),
                bytes(r.mem, false),
                growth(r.growth),
                bytes(r.io, true),
                r.threads.to_string(),
            ]
            .iter()
            .enumerate()
            {
                let width = cols[idx + 2];
                let ink = if idx == 3 && r.growth >= Some(128. * MIB) {
                    c.warn
                } else if value == "—" {
                    c.sub
                } else {
                    c.fg
                };
                p.num(value, [a, y, width - 9., height], 13, ink);
                a += width;
            }
        }
        if found.is_empty() {
            p.center("No matching processes", [x, top, w, 72.], 14, c.sub)
        }
        self.bar(p, x + w, top, n, found.len(), self.view.offset);
        let note = if tab == 1 {
            "VM totals may include multiple workloads."
        } else {
            "Double-click to inspect. Select a port for its owner."
        };
        if !self.quick_info(p, x, w) {
            self.btn(
                p,
                Hit::Diag(Control::ShowMore),
                [x, p.h - 39., 164., 33.],
                if self.diag.show_more {
                    "Hide restricted"
                } else {
                    "Show restricted"
                },
                self.diag.show_more,
            );
            p.label(note, [x + 178., p.h - 40., w - 283., 34.], 13, c.sub);
            p.num(
                &format!("{} rows", found.len()),
                [x + w - 100., p.h - 40., 98., 32.],
                14,
                c.sub,
            );
        }
    }
}
