use super::*;
use std::{collections::HashMap, path::Path};
use telemetry::locks;
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tool {
    Ports,
    Files,
    Quick(u16),
    Sort(usize),
    Export,
    Flush,
    Path,
    Scan,
    Release(Key, bool),
}
#[derive(Default)]
pub(super) struct Tools {
    pub files: bool,
    pub editing: bool,
    path: String,
    scanned: String,
    holders: Vec<(Key, String)>,
    busy: bool,
    message: String,
    col: usize,
    reverse: bool,
    quick: u16,
}
type Found = Result<Vec<(Key, String)>, String>;
impl App {
    pub(super) fn path_input(&mut self) -> &mut String {
        &mut self.tools.path
    }
    pub(super) fn found(&mut self, path: String, result: Found) {
        let t = &mut self.tools;
        t.busy = false;
        t.scanned = path;
        match result {
            Ok(v) => {
                t.message = if v.is_empty() {
                    "No file holders reported".into()
                } else {
                    format!("{} applications using files", v.len())
                };
                t.holders = v
            }
            Err(e) => {
                t.message = e;
                t.holders.clear()
            }
        }
    }
    fn scan(&mut self, action: Option<(Key, bool)>) {
        if self.demo {
            self.show("File actions unavailable in demo mode");
            return;
        }
        let t = &mut self.tools;
        if t.busy {
            return;
        }
        let path = if action.is_some() {
            t.scanned.clone()
        } else {
            t.path.trim().trim_matches('"').to_string()
        };
        if path.is_empty() {
            self.show("Enter a local file or folder path");
            return;
        }
        self.view.offset = 0;
        t.busy = true;
        t.holders.clear();
        t.message = "Scanning local files…".into();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let scan = || locks::holders(Path::new(&path));
            let mut result = scan();
            if let Some((k, kill)) = action {
                let message = if result
                    .as_ref()
                    .is_ok_and(|list| list.iter().any(|r| r.0 == k))
                {
                    let r = if kill {
                        apply(&[k], Action::End)
                    } else {
                        locks::request_close(k)
                    };
                    match r {
                        Ok(()) => {
                            thread::sleep(Duration::from_millis(1250));
                            result = scan();
                            if result.as_ref().is_ok_and(|v| v.iter().any(|i| i.0 == k)) {
                                "Still in use. Check the app for a save prompt and rescan.".into()
                            } else {
                                "Request sent. Review the updated results.".into()
                            }
                        }
                        Err(e) => e,
                    }
                } else {
                    "Could not verify the holder. No change made.".into()
                };
                let _ = tx.send(Event::Notice(message));
            }
            let _ = tx.send(Event::Found(path, result));
        });
    }
    fn port_rows(&self) -> Vec<(&Port, &str)> {
        let names: HashMap<_, _> = self
            .s
            .processes
            .iter()
            .map(|p| (p.key.pid, p.name.as_str()))
            .collect();
        let t = &self.tools;
        let q = self.view.query.trim().to_lowercase();
        let mut rows: Vec<_> = self
            .s
            .ports
            .iter()
            .filter_map(|v| {
                if t.quick != 0 && v.number != t.quick {
                    return None;
                }
                let name = names.get(&v.pid).copied().unwrap_or("Not available");
                if !q.is_empty()
                    && !format!(
                        "{name} {} {} {}:{} {} {}",
                        v.pid, v.protocol, v.address, v.number, v.state, v.remote
                    )
                    .to_lowercase()
                    .contains(&q)
                {
                    return None;
                }
                Some((v, name))
            })
            .collect();
        rows.sort_by(|(a, n), (b, m)| {
            let c = match t.col {
                0 => n.cmp(m),
                1 => a.pid.cmp(&b.pid),
                2 => a.protocol.cmp(&b.protocol),
                3 => a.number.cmp(&b.number),
                4 => a.address.cmp(&b.address),
                5 => a.state.cmp(&b.state),
                _ => a.remote.cmp(&b.remote),
            };
            if t.reverse { c.reverse() } else { c }
        });
        rows
    }
    pub(super) fn tool(&mut self, h: HWND, tool: Tool) {
        match tool {
            Tool::Files | Tool::Ports => {
                self.tools.files = tool == Tool::Files;
                self.view.offset = 0;
                self.view.query.clear()
            }
            Tool::Quick(v) => {
                self.tools.quick = v;
                self.view.offset = 0
            }
            Tool::Sort(i) => {
                let t = &mut self.tools;
                t.reverse = t.col == i && !t.reverse;
                t.col = i;
                self.view.offset = 0
            }
            Tool::Path => {
                self.focus = true;
                self.tools.editing = true;
            }
            Tool::Scan => self.scan(None),
            Tool::Release(key, kill) => {
                let Some((_, name)) = self.tools.holders.iter().find(|v| v.0 == key) else {
                    return;
                };
                let verb = if kill {
                    "End this process immediately"
                } else {
                    "Ask all windows of this app to close"
                };
                if confirm(
                    h,
                    &format!(
                        "{verb} to release files?\n\n{name} (PID {})\n{}\n\nUnsaved work may be lost.",
                        key.pid, self.tools.scanned
                    ),
                ) {
                    self.scan(Some((key, kill)))
                }
            }
            Tool::Export => {
                let selected = self
                    .port_rows()
                    .iter()
                    .map(|(v, _)| (*v).clone())
                    .collect::<Vec<_>>();
                if selected.is_empty() {
                    self.show("No ports to export");
                    return;
                }
                let s = Sample {
                    ports: selected,
                    processes: self.s.processes.clone(),
                    ..Default::default()
                };
                let tx = self.tx.clone();
                thread::spawn(move || {
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    let filename = format!("pulse-ports-{stamp}.csv");
                    let target = std::env::current_exe()
                        .unwrap_or_default()
                        .with_file_name(&filename);
                    let message = locks::export(&target, &s)
                        .err()
                        .unwrap_or_else(|| format!("Saved {filename} next to Pulse"));
                    let _ = tx.send(Event::Notice(message));
                });
            }
            Tool::Flush => {
                if self.demo {
                    self.show("Unavailable in demo mode");
                    return;
                }
                if confirm(h, "Flush the Windows DNS resolver cache for this PC?") {
                    let tx = self.tx.clone();
                    thread::spawn(move || {
                        let _ = tx.send(Event::Notice(
                            locks::flush_dns()
                                .err()
                                .unwrap_or_else(|| "DNS cache flushed".into()),
                        ));
                    });
                }
            }
        }
    }
    pub(super) fn tools_page(&mut self, p: &mut Paint, x: f32, w: f32) {
        let c = p.c;
        self.btn(
            p,
            Hit::Tool(Tool::Ports),
            [x, 80., 88., 34.],
            "Ports",
            !self.tools.files,
        );
        self.btn(
            p,
            Hit::Tool(Tool::Files),
            [x + 92., 80., 109., 34.],
            "File locks",
            self.tools.files,
        );
        if self.tools.files {
            let path = &self.tools.path;
            let active = self.tools.editing && self.focus;
            let text = if active {
                format!("{path}│")
            } else if path.is_empty() {
                "Type or paste a local file or folder path".into()
            } else {
                path.clone()
            };
            let r = [x, 131., w - 133., 42.];
            p.fill(r, 9., c.panel, true);
            self.hits.push((r, Hit::Tool(Tool::Path)));
            p.label(
                &text,
                [x + 12., 131., w - 161., 42.],
                14,
                if path.is_empty() { c.sub } else { c.fg },
            );
            if self.tools.busy {
                p.center("Scanning…", [x + w - 121., 131., 121., 42.], 14, c.sub)
            } else {
                self.btn(
                    p,
                    Hit::Tool(Tool::Scan),
                    [x + w - 121., 131., 121., 42.],
                    "Scan locks",
                    true,
                )
            }
            let t = &self.tools;
            let caption = if t.message.is_empty() {
                "Scans regular files, including files in subfolders".into()
            } else {
                format!("{}   ·   {}", t.message, t.scanned)
            };
            p.label(&caption, [x, 181., w, 36.], 13, c.sub);
            let n = ((p.h - 275.) / 54.).max(1.) as usize;
            let len = t.holders.len();
            self.scroll_max = len.saturating_sub(n);
            self.view.offset = self.view.offset.min(self.scroll_max);
            for i in 0..n.min(len) {
                let (k, name) = self.tools.holders[self.view.offset + i].clone();
                let y = 225. + 54. * i as f32;
                p.fill([x, y, w, 49.], 8., c.panel, true);
                p.label(&name, [x + 15., y, w - 394., 49.], -14, c.fg);
                p.num(
                    &format!("PID {}", k.pid),
                    [x + w - 372., y, 100., 49.],
                    13,
                    c.sub,
                );
                for (j, title) in ["Release lock", "End process"].iter().enumerate() {
                    let r = [x + w - 252. + 122. * j as f32, y + 7., 116., 35.];
                    self.area(p, Hit::Tool(Tool::Release(k, j == 1)), r, false);
                    p.center(title, r, -13, if j == 0 { c.warn } else { c.red })
                }
            }
            self.bar(p, x + w, 225., n, len, self.view.offset);
            p.label("Release asks the app to close. Directory-only handles and junctions are not scanned.",[x,p.h-43.,w,33.],12,c.sub);
            return;
        }
        self.btn(
            p,
            Hit::Tool(Tool::Export),
            [x + w - 221., 80., 108., 34.],
            "Export CSV",
            true,
        );
        let r = [x + w - 106., 80., 106., 34.];
        self.area(p, Hit::Tool(Tool::Flush), r, false);
        p.center("Flush DNS", r, -13, c.warn);
        for (i, v) in [0, 80, 443, 3000, 5173, 8080, 5432, 6379]
            .into_iter()
            .enumerate()
        {
            let label = if v == 0 {
                "All".into()
            } else {
                format!(":{v}")
            };
            self.btn(
                p,
                Hit::Tool(Tool::Quick(v)),
                [x + i as f32 * 72., 131., 68., 32.],
                &label,
                self.tools.quick == v,
            )
        }
        let y = 181.;
        let top = y + 42.;
        let n = ((p.h - top - 46.) / 35.).max(1.) as usize;
        p.fill([x, y, w, p.h - y - 42.], 11., c.panel, true);
        let widths = [
            (w - 350.) * 0.38,
            76.,
            88.,
            74.,
            (w - 350.) * 0.30,
            112.,
            (w - 350.) * 0.32,
        ];
        let mut left = x;
        for (i, title) in [
            "Process",
            "PID",
            "Protocol",
            "Port",
            "Local address",
            "State",
            "Remote",
        ]
        .iter()
        .enumerate()
        {
            let r = [left + 3., y + 5., widths[i] - 6., 32.];
            self.area(p, Hit::Tool(Tool::Sort(i)), r, false);
            let mark = if self.tools.col != i {
                ""
            } else if self.tools.reverse {
                " ↓"
            } else {
                " ↑"
            };
            p.label(
                &format!("{title}{mark}"),
                [left + 10., y, widths[i] - 11., 42.],
                -12,
                c.sub,
            );
            left += widths[i];
        }
        let rows = self.port_rows();
        let len = rows.len();
        let offset = self.view.offset.min(len.saturating_sub(n));
        for (j, (v, name)) in rows.iter().skip(offset).take(n).enumerate() {
            let y = top + j as f32 * 35.;
            p.line((x + 1., y), (x + w - 1., y), c.edge, 0.6);
            let mut left = x;
            for (i, s) in [
                *name,
                &v.pid.to_string(),
                &v.protocol,
                &v.number.to_string(),
                &v.address,
                &v.state,
                &v.remote,
            ]
            .iter()
            .enumerate()
            {
                let r = [left + 10., y, widths[i] - 14., 35.];
                if i == 1 || i == 3 {
                    p.num(s, [r[0], y, 48., 35.], 13, c.fg)
                } else {
                    p.label(s, r, 13, if i == 0 { c.fg } else { c.sub })
                }
                left += widths[i];
            }
        }
        if rows.is_empty() {
            p.center(
                if self.s.ports_ok {
                    "No matching ports"
                } else {
                    "Not available"
                },
                [x, top, w, 76.],
                14,
                c.sub,
            )
        }
        self.bar(p, x + w, top, n, len, offset);
        self.scroll_max = len.saturating_sub(n);
        self.view.offset = offset;
        p.label(
            &format!("{len} endpoints   ·   TCP and UDP   ·   IPv4 and IPv6"),
            [x, p.h - 41., w, 34.],
            12,
            c.sub,
        );
    }
}
