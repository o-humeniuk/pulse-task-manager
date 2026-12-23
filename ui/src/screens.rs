use super::*;
const NAV: [(&str, usize); 5] = [
    ("Processes", 0),
    ("Locks & Ports", 2),
    ("Performance", 1),
    ("Diagnostics", 4),
    ("Settings", 3),
];
impl App {
    pub(super) fn area(&mut self, p: &Paint, hit: Hit, r: Rect, active: bool) -> bool {
        self.hits.push((r, hit));
        let hover = inside(r, self.mouse);
        if active || hover {
            p.fill(r, 7., if active { p.c.hover } else { p.c.soft }, false)
        }
        hover
    }
    pub(super) fn btn(&mut self, p: &mut Paint, hit: Hit, r: Rect, label: &str, active: bool) {
        let hovered = self.area(p, hit, r, active);
        p.center(
            label,
            r,
            -13,
            if hovered || active { p.c.fg } else { p.c.sub },
        )
    }
    /// The Windows CPU limit card on the Settings page.
    fn limits(&mut self, p: &mut Paint, x: f32, body: f32) {
        let c = p.c;
        p.fill([x, 180., body, 172.], 12., c.panel, true);
        p.label("CPU limit", [x + 22., 192., 300., 30.], 16, c.fg);
        let note = [x + 22., 222., body - 44., 24.];
        let limits = match &self.power {
            Some(Ok(limits)) => limits.clone(),
            Some(Err(_)) => return p.label("Not available", note, 13, c.sub),
            None => return p.label("Reading…", note, 13, c.sub),
        };
        p.label(
            &format!(
                "Windows maximum processor state  ·  {} plan  ·  stays after Pulse closes",
                limits.plan
            ),
            note,
            13,
            c.sub,
        );
        let rows = [
            ("Plugged in", power::Source::Ac, limits.ac),
            ("On battery", power::Source::Dc, limits.dc),
        ];
        let count = power::PRESETS.len();
        for (j, (name, source, value)) in rows.into_iter().enumerate() {
            let y = 258. + j as f32 * 44.;
            p.label(name, [x + 22., y, 110., 36.], 14, c.fg);
            p.num(&format!("{value}%"), [x + 132., y, 56., 36.], 13, c.fg);
            for (i, preset) in power::PRESETS.into_iter().enumerate() {
                // A value that is not offered, such as 85%, highlights no button.
                self.btn(
                    p,
                    Hit::Limit(source, preset),
                    [x + body - 14. - (count - i) as f32 * 62., y, 54., 36.],
                    &preset.to_string(),
                    preset == value,
                );
            }
        }
    }
    pub(super) fn screen(&mut self, p: &mut Paint) {
        let c = p.c;
        let w = p.w;
        let h = p.h;
        let side = if w < 1060. { 158. } else { 184. };
        let x = side + 20.;
        let body = w - x - 20.;
        p.fill([0., 0., side, h], 0., c.panel, false);
        p.line((side, 0.), (side, h), c.edge, 1.);
        p.path(
            20.,
            21.,
            &[
                (0, 10),
                (5, 10),
                (9, 1),
                (14, 19),
                (18, 7),
                (21, 10),
                (26, 10),
            ],
            c.fg,
        );
        p.label(
            if self.demo && side < 180. {
                "Demo"
            } else if self.demo {
                "Pulse • Demo"
            } else {
                "Pulse"
            },
            [56., 10., side - 60., 42.],
            18,
            c.fg,
        );
        for &(title, n) in &NAV {
            let y = if n == 3 {
                h - 58.
            } else {
                78. + n.min(3) as f32 * 46.
            };
            let active = self.page == n;
            self.area(p, Hit::Page(n), [10., y, side - 20., 40.], active);
            let ink = if active { c.fg } else { c.sub };
            let (a, b) = (23., y + 12.);
            match n {
                4 => {
                    p.path(a, b, &[(0, 3), (5, 8), (0, 13)], ink);
                    p.path(a, b, &[(8, 13), (17, 13)], ink)
                }
                0 => {
                    for i in 0..3 {
                        let d = i as f32 * 6.;
                        p.line((a, b + d), (a + 3., b + d), ink, 1.7);
                        p.line((a + 6., b + d), (a + 17., b + d), ink, 1.5)
                    }
                }
                1 => p.path(
                    a,
                    b,
                    &[
                        (0, 15),
                        (0, 0),
                        (0, 15),
                        (17, 15),
                        (0, 15),
                        (5, 7),
                        (9, 10),
                        (16, 1),
                    ],
                    ink,
                ),
                2 => {
                    p.path(
                        a,
                        b,
                        &[(3, 7), (3, 4), (5, 1), (11, 1), (13, 4), (13, 7)],
                        ink,
                    );
                    p.path(a, b, &[(1, 7), (15, 7), (15, 16), (1, 16), (1, 7)], ink)
                }
                _ => {
                    for i in 0..3 {
                        let d = i as f32 * 6.;
                        let l = if i == 1 { 12. } else { 5. };
                        p.line((a, b + d), (a + 17., b + d), ink, 1.3);
                        p.fill([a + l - 2., b + d - 2.5, 4., 5.], 1., ink, false)
                    }
                }
            }
            p.label(title, [49., y, side - 59., 40.], -14, ink);
        }
        p.label(
            NAV.iter().find(|v| v.1 == self.page).unwrap().0,
            [x, 9., 153., 44.],
            20,
            c.fg,
        );
        let search = w - 478.;
        let space = search - x - 148.;
        if space > 115. {
            let line = if space > 202. {
                format!(
                    "CPU {}   RAM {}",
                    percent(self.s.cpu),
                    percent(usage(&self.s))
                )
            } else {
                {
                    let compact = |n: Option<f64>| {
                        n.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "—".into())
                    };
                    format!(
                        "CPU {} RAM {}",
                        compact(self.s.cpu),
                        compact(usage(&self.s))
                    )
                }
            };
            p.num(
                &line,
                [x + 142., 10., space - 8., 42.],
                if space < 160. { 11 } else { 13 },
                c.sub,
            )
        }
        let sr = [search, 15., 168., 33.];
        p.fill(sr, 8., c.panel, true);
        self.hits.push((sr, Hit::Search));
        p.path(
            search + 12.,
            24.,
            &[
                (5, 0),
                (9, 1),
                (11, 5),
                (9, 9),
                (5, 11),
                (1, 9),
                (0, 5),
                (1, 1),
                (5, 0),
                (9, 1),
                (11, 5),
                (9, 9),
                (15, 15),
            ],
            c.sub,
        );
        let q = &self.view.query;
        let content = if self.focus && !self.run && !self.tools.editing {
            format!("{q}│")
        } else if q.is_empty() {
            "Search   Ctrl+K".into()
        } else {
            q.clone()
        };
        p.label(
            &content,
            [search + 34., 15., 110., 33.],
            13,
            if self.focus { c.fg } else { c.sub },
        );
        if !q.is_empty() {
            self.btn(p, Hit::Clear, [search + 143., 18., 22., 26.], "×", false)
        }
        let r = [w - 300., 15., 126., 33.];
        p.fill(r, 8., c.panel, true);
        self.area(p, Hit::Run, r, false);
        p.center("+  Run New Task", r, -13, c.fg);
        for (i, hit) in [Hit::Pin, Hit::Min, Hit::Max, Hit::Close]
            .into_iter()
            .enumerate()
        {
            let a = w - 166. + i as f32 * 41.;
            let hover = self.area(p, hit, [a, 11., 38., 40.], i == 0 && self.pin);
            let ink = if i == 3 && hover { c.red } else { c.fg };
            let pts: &[(i8, i8)] = match i {
                0 => &[
                    (2, 0),
                    (12, 0),
                    (10, 1),
                    (10, 7),
                    (13, 10),
                    (1, 10),
                    (4, 7),
                    (4, 1),
                    (2, 0),
                ],
                1 => &[(1, 8), (13, 8)],
                2 => &[(2, 2), (13, 2), (13, 13), (2, 13), (2, 2)],
                _ => &[(2, 2), (13, 13)],
            };
            p.path(a + 12., 24., pts, ink);
            if i == 0 {
                p.path(a + 12., 24., &[(7, 10), (7, 16)], ink)
            }
            if i == 3 {
                p.path(a + 12., 24., &[(13, 2), (2, 13)], ink)
            }
        }
        p.line((side, 62.), (w, 62.), c.edge, 1.);
        match self.page {
            0 | 4 if self.ins.is_some() => self.inspector(p, x, body),
            0 => self.processes(p, x, body),
            1 => self.performance(p, x, body),
            2 => self.tools_page(p, x, body),
            4 => self.diagnostics(p, x, body),
            _ => {
                p.fill([x, 82., body, 86.], 12., c.panel, true);
                p.label("Theme", [x + 22., 82., 150., 86.], 16, c.fg);
                for (j, t) in [Theme::Dark, Theme::Light].into_iter().enumerate() {
                    self.btn(
                        p,
                        Hit::Theme(t),
                        [x + body - 216. + j as f32 * 98., 107., 90., 36.],
                        if j == 0 { "Dark" } else { "Light" },
                        t == self.theme,
                    )
                }
                self.limits(p, x, body);
            }
        }
        if self.run {
            let r = [w - 478., 62., 424., 110.];
            p.fill(r, 12., c.panel, true);
            p.label(
                "Application name or path    ·    Enter to launch",
                [r[0] + 16., 71., 400., 32.],
                -14,
                c.fg,
            );
            p.fill([r[0] + 16., 112., 390., 38.], 6., c.bg, true);
            p.label(
                &format!("{}│", self.input),
                [r[0] + 25., 112., 372., 38.],
                14,
                c.fg,
            );
            self.hits.retain(|(b, _)| b[1] < 62.);
        }
        if Instant::now() < self.until {
            let r = [x + 12., h - 68., body - 24., 46.];
            p.fill(r, 10., c.fg, false);
            p.center(&self.notice, r, 14, c.bg)
        }
    }
    fn processes(&mut self, p: &mut Paint, x: f32, w: f32) {
        let c = p.c;
        let cw = (w - 36.) / 4.;
        for (j, title) in ["CPU", "Memory", "Disk", "Network"].iter().enumerate() {
            let f = |s: &Sample| match j {
                0 => s.cpu,
                1 => usage(s),
                2 => s.disk,
                _ => s.net,
            };
            let val = f(&self.s);
            let txt = if j <= 1 {
                percent(val)
            } else {
                bytes(val, true)
            };
            let a = x + (cw + 12.) * j as f32;
            p.fill([a, 82., cw, 122.], 12., c.panel, true);
            p.label(title, [a + 15., 91., cw - 30., 24.], -13, c.sub);
            let ink = if j < 2 && val >= Some(85.) {
                c.warn
            } else {
                c.fg
            };
            p.num(
                &txt,
                [
                    a + 12.,
                    113.,
                    (txt.chars().count() as f32 * 13.45 + 2.).min(cw - 22.),
                    34.,
                ],
                24,
                ink,
            );
            let hist: Vec<_> = self
                .hist
                .0
                .iter()
                .chain([&self.s])
                .rev()
                .take(60)
                .map(f)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let max = if j <= 1 {
                100.
            } else {
                hist.iter().flatten().copied().fold(1., f64::max)
            };
            p.chart([a + 15., 154., cw - 30., 36.], &hist, max, ink);
        }
        let mut at = x;
        for (i, label) in FILTERS.iter().enumerate() {
            let width = [46., 58., 103., 74., 97.][i];
            self.btn(
                p,
                Hit::Filter(i),
                [at, 222., width, 33.],
                label,
                i == self.view.filter,
            );
            at += width + 3.;
        }
        for (j, label) in ["Simple", "Pro"].iter().enumerate() {
            self.btn(
                p,
                Hit::Mode(j == 1),
                [x + w - 141. + j as f32 * 72., 222., 69., 33.],
                label,
                (j == 1) == self.view.pro,
            )
        }
        let rows = self.view.rows(&self.s.processes);
        let folding = self.view.pro && self.view.query.trim().is_empty();
        if folding {
            let open = rows.iter().any(|r| r.parent && r.hidden == 0);
            self.btn(
                p,
                Hit::FoldAll,
                [x + w - 249., 222., 100., 33.],
                if open { "Collapse all" } else { "Expand all" },
                false,
            );
        }
        let y = 272.;
        let top = y + 40.;
        let n = ((p.h - top - 45.) / 38.).max(1.) as usize;
        let widths = if w >= 860. {
            [w - 584., 108., 75., 75., 112., 108., 106.]
        } else {
            [w - 523., 94., 65., 65., 99., 100., 100.]
        };
        p.fill([x, y, w, p.h - y - 42.], 12., c.panel, true);
        let mut left = x;
        let pid_width = 64.;
        for (i, width) in [(0, widths[0] - pid_width), (PID_COLUMN, pid_width)]
            .into_iter()
            .chain(widths.iter().copied().enumerate().skip(1))
        {
            let r = [left + 3., y + 4., width - 6., 32.];
            self.area(p, Hit::Sort(i), r, false);
            let arrow = if self.view.col != i {
                ""
            } else if self.view.reverse {
                " ↓"
            } else {
                " ↑"
            };
            let text = format!("{}{arrow}", COLUMNS[i]);
            if i < 2 {
                p.label(&text, [left + 14., y, width - 14., 40.], -12, c.sub)
            } else {
                p.num(&text, [left, y, width - 12., 40.], 13, c.sub)
            }
            left += width;
        }
        self.scroll_max = rows.len().saturating_sub(n);
        self.view.offset = self.view.offset.min(self.scroll_max);
        self.order = rows.iter().map(|r| (r.p.key, r.members.clone())).collect();
        for (j, r) in rows.iter().skip(self.view.offset).take(n).enumerate() {
            let y = top + 38. * j as f32;
            let t = &r.p;
            p.line((x + 1., y), (x + w - 1., y), c.edge, 0.7);
            self.area(
                p,
                Hit::Row(t.key),
                [x + 4., y + 2., w - 8., 34.],
                self.picks.contains(&t.key),
            );
            let depth = r.depth.min(5) as f32 * 11.;
            // The tree needs room for an arrow in front of every icon.
            let start = x + 14. + depth + if folding { 14. } else { 0. };
            if folding && r.parent {
                let arrow = [start - 21., y + 2., 20., 34.];
                self.hits.push((arrow, Hit::Fold(t.key)));
                let ink = if inside(arrow, self.mouse) {
                    c.fg
                } else {
                    c.sub
                };
                if r.hidden > 0 {
                    p.path(start - 12., y + 15., &[(0, 0), (4, 4), (0, 8)], ink)
                } else {
                    p.path(start - 14., y + 17., &[(0, 0), (4, 4), (8, 0)], ink)
                }
            } else if r.depth > 0 {
                p.path(start - 9., y + 11., &[(0, 0), (0, 9), (6, 9)], c.sub)
            }
            let initials = t
                .name
                .chars()
                .next()
                .unwrap_or(' ')
                .to_uppercase()
                .to_string();
            p.fill([start, y + 7., 24., 24.], 6., c.hover, false);
            p.center(&initials, [start, y + 7., 24., 24.], -12, c.fg);
            let suffix = if r.members.len() > 1 {
                format!("×{}", r.members.len())
            } else {
                t.key.pid.to_string()
            };
            let name = if r.hidden > 0 {
                format!("{}   +{}", t.name, r.hidden)
            } else {
                t.name.clone()
            };
            p.label(
                &name,
                [start + 34., y, x + widths[0] - pid_width - start - 38., 38.],
                14,
                c.fg,
            );
            p.num(
                &suffix,
                [x + widths[0] - pid_width, y, pid_width - 12., 38.],
                12,
                c.sub,
            );
            let mut a = x + widths[0];
            p.label(
                status(t),
                [a + 14., y, widths[1] - 10., 38.],
                12,
                if t.eco { c.eco } else { c.sub },
            );
            a += widths[1];
            for (i, text) in [
                percent(t.cpu),
                percent(t.gpu),
                bytes(t.memory, false),
                bytes(t.disk, true),
                bytes(t.net, true),
            ]
            .iter()
            .enumerate()
            {
                let dw = widths[i + 2];
                let ink = if text == "—" {
                    c.sub
                } else if i == 0 && t.cpu >= Some(20.) {
                    c.warn
                } else {
                    c.fg
                };
                p.num(text, [a, y, dw - 12., 38.], 13, ink);
                a += dw;
            }
        }
        if rows.is_empty() {
            p.center(
                if self.s.processes.is_empty() {
                    "Sampling…"
                } else {
                    "No matching processes"
                },
                [x, top, w, 100.],
                14,
                c.sub,
            )
        }
        self.bar(p, x + w, top, n, rows.len(), self.view.offset);
        if self.quick_info(p, x, w) {
            return;
        }
        p.label(
            &format!(
                "{} {}    ·    Double-click to inspect    ·    Del to end",
                rows.iter().map(|r| 1 + r.hidden).sum::<usize>(),
                if self.view.pro { "processes" } else { "groups" }
            ),
            [x + 3., p.h - 39., 320., 34.],
            12,
            c.sub,
        );
        p.num(
            if self.demo {
                "Demo data"
            } else {
                "Disk I/O includes all I/O  ·  Network unavailable"
            },
            [x + 300., p.h - 39., w - 302., 34.],
            12,
            c.sub,
        )
    }
    pub(super) fn bar(&self, p: &Paint, right: f32, top: f32, n: usize, len: usize, offset: usize) {
        if len > n {
            let h = p.h - top - 48.;
            let size = (h * n as f32 / len as f32).max(20.);
            p.fill(
                [
                    right - 6.,
                    top + (h - size) * offset as f32 / (len - n) as f32,
                    3.,
                    size,
                ],
                1.5,
                p.c.sub,
                false,
            )
        }
    }

    pub(super) fn quick_info(&mut self, p: &mut Paint, x: f32, w: f32) -> bool {
        if self.picks.keys().len() > 1 {
            let c = p.c;
            let r = [x, p.h - 40., w, 38.];
            p.fill(r, 7., c.panel, true);
            p.label(
                &format!("{} rows selected", self.picks.keys().len()),
                [x + 12., r[1], 200., 38.],
                -14,
                c.fg,
            );
            p.num(
                "Del to end  ·  Esc to clear",
                [x + 212., r[1], w - 226., 38.],
                12,
                c.sub,
            );
            return true;
        }
        let Some(key) = self.picks.single().copied() else {
            return false;
        };
        let Some(t) = self.s.processes.iter().find(|t| t.key == key) else {
            return false;
        };
        let c = p.c;
        let n = self
            .s
            .ports
            .iter()
            .filter(|v| v.pid == key.pid && key.pid != 0)
            .count();
        let r = [x, p.h - 40., w, 38.];
        p.fill(r, 7., c.panel, true);
        p.label(&t.name, [x + 12., r[1], w - 510., 38.], -14, c.fg);
        p.label(
            &format!(
                "PID {}    ·    {} threads    ·    {} endpoints    ·    {}",
                key.pid,
                t.threads,
                n,
                bytes(t.memory, false)
            ),
            [x + w - 487., r[1], 375., 38.],
            12,
            c.sub,
        );
        self.btn(
            p,
            Hit::Member(key),
            [x + w - 108., r[1] + 3., 102., 32.],
            "Inspect   ↵",
            true,
        );
        true
    }
    fn inspector(&mut self, p: &mut Paint, x: f32, w: f32) {
        let c = p.c;
        let mut ins = self.ins.take().unwrap();
        self.btn(p, Hit::Back, [x, 81., 85., 32.], "‹   Back", true);
        let key = ins.key;
        let current = self.s.processes.iter().find(|r| r.key == key).cloned();
        let Some(t) = current else {
            p.center("Process has exited", [x, 150., w, 120.], 18, c.sub);
            self.ins = Some(ins);
            return;
        };
        p.process_title(&t.name, key.pid, [x + 102., 78., w - 105., 38.]);
        let left = w - 294.;
        let d = &ins.details;
        let restricted = key.pid <= 4
            || key.birth == 0
            || key.pid == std::process::id()
            || (!self.demo && !d.allowed);
        let siblings = self
            .s
            .processes
            .iter()
            .filter(|v| v.name.eq_ignore_ascii_case(&t.name))
            .count();
        let mut tabs = vec!["Overview", "Threads", "Modules", "Ports"];
        if siblings > 1 {
            tabs.push("Group")
        }
        if ins.tab >= tabs.len() {
            ins.tab = 0;
            ins.scroll = 0
        }
        let tw = (left - 8.) / tabs.len() as f32;
        for (i, title) in tabs.iter().enumerate() {
            self.btn(
                p,
                Hit::Tab(i),
                [x + (i as f32) * tw, 131., tw - 2., 36.],
                title,
                i == ins.tab,
            );
        }
        let endpoints = self
            .s
            .ports
            .iter()
            .filter(|v| v.pid == key.pid && key.pid != 0)
            .collect::<Vec<_>>();
        if ins.tab == 0 {
            self.scroll_max = 0;
            let protected = key.pid == 0 || key.pid == 4;
            if protected {
                p.fill([x, 184., left, 152.], 12., c.panel, true);
                p.label(
                    if key.pid == 0 {
                        "System idle time"
                    } else {
                        "Windows kernel"
                    },
                    [x + 18., 195., left - 36., 38.],
                    19,
                    c.fg,
                );
                p.label(
                    if key.pid == 0 {
                        "This entry represents unused CPU capacity."
                    } else {
                        "This entry accounts for Windows kernel work."
                    },
                    [x + 18., 238., left - 36., 30.],
                    15,
                    c.sub,
                );
                p.label(
                    "Manage individual apps from Processes.",
                    [x + 18., 272., left - 36., 30.],
                    15,
                    c.sub,
                );
            } else {
                let cw = (left - 12.) / 2.;
                let ch = ((p.h - 355.) / 2.).clamp(96., 158.);
                for (i, (title, value)) in [
                    ("CPU", percent(t.cpu)),
                    ("Working set", bytes(t.memory, false)),
                    ("I/O rate", bytes(t.disk, true)),
                    ("GPU", percent(t.gpu)),
                ]
                .into_iter()
                .enumerate()
                {
                    let a = x + (cw + 12.) * (i % 2) as f32;
                    let y = 181. + (ch + 10.) * (i / 2) as f32;
                    p.fill([a, y, cw, ch], 11., c.panel, true);
                    p.label(title, [a + 15., y + 7., cw - 30., 23.], -14, c.sub);
                    let text = if value == "—" {
                        "Not available"
                    } else {
                        &value
                    };
                    p.label(
                        text,
                        [a + 15., y + 29., cw - 25., 31.],
                        if value == "—" { 16 } else { 21 },
                        c.fg,
                    );
                    let points = self.diag.series(key, i);
                    let max = if i == 0 || i == 3 {
                        100.
                    } else {
                        points.iter().flatten().copied().fold(1., f64::max)
                    };
                    if points.iter().any(Option::is_some) {
                        p.chart([a + 15., y + 65., cw - 30., ch - 77.], &points, max, c.fg)
                    }
                }
            }
            let y = if protected {
                350.
            } else {
                181. + 2. * (((p.h - 355.) / 2.).clamp(96., 158.) + 10.)
            };
            p.fill([x, y, left, 126.], 11., c.panel, true);
            let parent = self
                .s
                .processes
                .iter()
                .find(|v| v.key.pid == t.parent && v.key.pid != 0 && v.key.birth <= key.birth)
                .map(|v| format!("{}   ·   PID {}", v.name, t.parent))
                .unwrap_or_else(|| "Not available".into());
            for (i, (title, val)) in [
                ("Parent", parent),
                ("Threads", t.threads.to_string()),
                (
                    "Endpoints",
                    format!(
                        "{} total    ·    {} listening or bound",
                        endpoints.len(),
                        endpoints.iter().filter(|v| v.serving()).count()
                    ),
                ),
            ]
            .iter()
            .enumerate()
            {
                let b = y + 6. + i as f32 * 38.;
                p.label(title, [x + 16., b, 104., 38.], 13, c.sub);
                p.label(val, [x + 122., b, left - 135., 38.], 14, c.fg);
            }
            if !endpoints.is_empty() && y + 174. < p.h {
                self.btn(
                    p,
                    Hit::Diag(Control::Ports(key)),
                    [x, y + 138., 191., 34.],
                    "View hosts and ports",
                    true,
                )
            }
        } else {
            p.fill([x, 180., left, p.h - 201.], 12., c.panel, true);
            let mut group = vec![];
            let lines = match ins.tab {
                1 => d.threads.clone(),
                2 => d.modules.clone(),
                3 => endpoints
                    .iter()
                    .map(|v| format!("{}   {}     {}", v.protocol, v.endpoint(), v.state))
                    .collect(),
                _ => self
                    .s
                    .processes
                    .iter()
                    .filter(|v| v.name.eq_ignore_ascii_case(&t.name))
                    .map(|v| {
                        group.push(v.key);
                        format!("{}     {}", v.name, bytes(v.memory, false))
                    })
                    .collect(),
            };
            let n = ((p.h - 250.) / 39.).max(1.) as usize;
            self.scroll_max = lines.len().saturating_sub(n);
            ins.scroll = ins.scroll.min(self.scroll_max);
            p.label(
                &format!("{} {}", lines.len(), tabs[ins.tab].to_lowercase()),
                [x + 17., 189., 168., 36.],
                15,
                c.fg,
            );
            if ins.tab == 3 && !lines.is_empty() {
                self.btn(
                    p,
                    Hit::Diag(Control::Ports(key)),
                    [x + left - 206., 188., 190., 34.],
                    "View hosts and ports",
                    true,
                )
            } else if !restricted && ins.tab <= 2 {
                self.btn(
                    p,
                    Hit::RefreshInspector,
                    [x + left - 129., 188., 112., 34.],
                    "Refresh",
                    true,
                )
            }
            for (j, s) in lines.iter().enumerate().skip(ins.scroll).take(n) {
                let r = [
                    x + 10.,
                    227. + 39. * (j - ins.scroll) as f32,
                    left - 20.,
                    38.,
                ];
                if let Some(&k) = group.get(j) {
                    self.area(p, Hit::Member(k), r, k == key);
                }
                p.line((r[0], r[1]), (r[0] + r[2], r[1]), c.edge, 0.6);
                let mut start = r[0] + 9.;
                if let Some(k) = group.get(j) {
                    p.num(
                        &format!("PID {}", k.pid),
                        [start, r[1], 84., 38.],
                        12,
                        c.sub,
                    );
                    start += 98.;
                }
                p.label(s, [start, r[1], r[0] + r[2] - start - 9., 38.], 14, c.fg);
            }
            if lines.is_empty() {
                p.center(
                    if ins.tab == 3 && self.s.ports_ok {
                        "No open ports"
                    } else {
                        "Not available"
                    },
                    [x, 240., left, 80.],
                    16,
                    c.sub,
                )
            }
            self.bar(p, x + left, 227., n, lines.len(), ins.scroll);
        }
        let a = x + left + 16.;
        if restricted {
            p.fill([a, 134., 278., 157.], 12., c.panel, true);
            p.label("Read only", [a + 18., 149., 240., 32.], 18, c.fg);
            for (i, line) in [
                "Windows protects this process",
                "or its identity is unavailable.",
                "Process controls are disabled.",
            ]
            .iter()
            .enumerate()
            {
                p.label(line, [a + 18., 190. + 26. * i as f32, 243., 26.], 14, c.sub)
            }
            self.ins = Some(ins);
            return;
        }
        let end_y = (p.h - 123.).min(418.);
        p.fill([a, 134., 278., end_y - 134. + 99.], 12., c.panel, true);
        let a = a + 16.;
        p.label(
            &format!(
                "Priority   ·   {}",
                if d.priority.is_empty() {
                    "Not available"
                } else {
                    &d.priority
                }
            ),
            [a, 144., 245., 30.],
            -14,
            c.fg,
        );
        for (i, (label, v)) in [
            ("Idle", IDLE_PRIORITY_CLASS),
            ("Below normal", BELOW_NORMAL_PRIORITY_CLASS),
            ("Normal", NORMAL_PRIORITY_CLASS),
            ("Above normal", ABOVE_NORMAL_PRIORITY_CLASS),
        ]
        .into_iter()
        .enumerate()
        {
            self.btn(
                p,
                Hit::Action(Action::Priority(v), false),
                [
                    a + (i % 2) as f32 * 124.,
                    179. + (i / 2) as f32 * 33.,
                    121.,
                    31.,
                ],
                label,
                d.priority == label,
            )
        }
        p.label(
            &if d.affinity == 0 {
                "CPU affinity".into()
            } else {
                format!("CPU affinity   ·   {} cores", d.affinity.count_ones())
            },
            [a, 249., 244., 31.],
            -14,
            c.fg,
        );
        if d.system_mask > 0 {
            let one = 1usize << d.system_mask.trailing_zeros();
            let half = (0..usize::BITS)
                .filter(|i| d.system_mask & (1usize << i) != 0)
                .take((d.system_mask.count_ones() as usize).div_ceil(2))
                .fold(0, |m, i| m | (1usize << i));
            for (j, (label, v)) in [("One", one), ("Half", half), ("All", d.system_mask)]
                .into_iter()
                .enumerate()
            {
                self.btn(
                    p,
                    Hit::Action(Action::Affinity(v), false),
                    [a + j as f32 * 82., 284., 79., 32.],
                    label,
                    d.affinity == v,
                )
            }
        } else {
            p.label("Not available", [a, 284., 240., 32.], 13, c.sub)
        }
        let r = [a, 333., 246., 36.];
        self.area(p, Hit::Action(Action::Efficiency(!t.eco), false), r, true);
        p.center(
            if t.eco {
                "Efficiency mode   ·   On"
            } else {
                "Efficiency mode   ·   Off"
            },
            r,
            -14,
            if t.eco { c.eco } else { c.fg },
        );
        for i in 0..2 {
            let r = [a, end_y + i as f32 * 43., 246., 36.];
            p.fill(r, 7., c.panel, true);
            self.area(p, Hit::Action(Action::End, i == 1), r, false);
            p.center(
                if i == 0 {
                    "End process"
                } else {
                    "End process tree"
                },
                r,
                -14,
                c.red,
            )
        }
        self.ins = Some(ins);
    }
}
