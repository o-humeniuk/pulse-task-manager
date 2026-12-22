use super::*;
use std::{collections::HashMap, path::Path};
use telemetry::locks;
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tool {
    Listening,
    Select(usize),
    Return,
    Stop(endpoint::Stop),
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
#[derive(Clone)]
pub(super) struct Selection {
    port: Port,
    key: Key,
    name: String,
}
impl Selection {
    fn can_stop(&self) -> bool {
        self.key.birth != 0
            && self.key.pid > 4
            && self.key.pid != std::process::id()
            && self.port.serving()
    }
}
#[derive(Default)]
pub(super) struct Tools {
    pub selection: Option<Selection>,
    shown: Vec<Selection>,
    listening: bool,
    pub stopping: bool,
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
impl Tools {
    pub(super) fn port_filter(&mut self) {
        self.selection = None;
        self.files = false;
        self.quick = 0;
        self.listening = false;
    }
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
                if t.listening && !v.serving() {
                    return None;
                }
                if t.quick != 0 && v.number != t.quick {
                    return None;
                }
                let name = names.get(&v.pid).copied().unwrap_or("Not available");
                if let Some(pid) = q.strip_prefix("pid:") {
                    return (pid.parse::<u32>() == Ok(v.pid)).then_some((v, name));
                }
                if let Some(port) = q.strip_prefix(':').and_then(|q| q.parse::<u16>().ok()) {
                    return (port == v.number).then_some((v, name));
                }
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
            Tool::Select(i) => self.tools.selection = self.tools.shown.get(i).cloned(),
            Tool::Return => self.tools.selection = None,
            Tool::Stop(action) => self.stop_port(h, action),
            Tool::Listening => {
                self.tools.listening = !self.tools.listening;
                self.view.offset = 0
            }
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
        if self.tools.selection.is_some() {
            return self.port_detail(p, x, w);
        }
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
                p.label(&name, [x + 15., y, w - 394., 49.], 14, c.fg);
                p.num(
                    &format!("PID {}", k.pid),
                    [x + w - 372., y, 100., 49.],
                    12,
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
        let toggle = [x + w - 149., 131., 149., 32.];
        self.btn(
            p,
            Hit::Tool(Tool::Listening),
            toggle,
            "Listening only",
            self.tools.listening,
        );
        let y = 181.;
        let top = y + 40.;
        let rh = 46.;
        let n = ((p.h - top - 46.) / rh).max(1.) as usize;
        p.fill([x, y, w, p.h - y - 42.], 11., c.panel, true);
        let flexible = w - 340.;
        let widths = [
            flexible * 0.37,
            62.,
            64.,
            108.,
            flexible * 0.31,
            flexible * 0.32,
            106.,
        ];
        let mut left = x;
        for (i, (title, sort)) in [
            ("Process", 0),
            ("PID", 1),
            ("Port", 3),
            ("State", 5),
            ("Local host", 4),
            ("Remote", 6),
            ("Action", 7),
        ]
        .into_iter()
        .enumerate()
        {
            let r = [left + 2., y + 4., widths[i] - 4., 32.];
            if sort != 7 {
                self.area(p, Hit::Tool(Tool::Sort(sort)), r, false);
            }
            let arrow = if self.tools.col != sort {
                ""
            } else if self.tools.reverse {
                " ↓"
            } else {
                " ↑"
            };
            let text = format!("{title}{arrow}");
            if sort == 1 {
                p.num(&text, [left, y, widths[i] - 10., 40.], 13, c.sub);
            } else {
                p.label(&text, [left + 12., y, widths[i] - 13., 40.], -12, c.sub);
            }
            left += widths[i];
        }
        let rows = self.port_rows();
        let len = rows.len();
        let offset = self.view.offset.min(len.saturating_sub(n));
        let shown: Vec<_> = rows
            .into_iter()
            .skip(offset)
            .take(n)
            .map(|(v, name)| Selection {
                key: self
                    .s
                    .processes
                    .iter()
                    .find(|p| p.key.pid == v.pid)
                    .map(|p| p.key)
                    .unwrap_or_default(),
                port: v.clone(),
                name: name.to_owned(),
            })
            .collect();
        for (j, s) in shown.iter().enumerate() {
            let y = top + j as f32 * rh;
            let v = &s.port;
            p.line((x + 1., y), (x + w - 1., y), c.edge, 0.75);
            self.area(
                p,
                Hit::Tool(Tool::Select(j)),
                [x + 4., y + 2., w - 8., rh - 4.],
                false,
            );
            p.label(&s.name, [x + 12., y, widths[0] - 16., rh], 14, c.fg);
            p.num(
                &v.pid.to_string(),
                [x + widths[0], y, widths[1] - 10., rh],
                12,
                c.sub,
            );
            let mut a = x + widths[0] + widths[1] + 12.;
            let (remote, remote_port) = v.remote.rsplit_once(':').unwrap_or(("—", ""));
            let lines = [
                (v.number.to_string(), v.protocol.clone()),
                (
                    v.state.clone(),
                    if v.address.contains(':') {
                        "IPv6"
                    } else {
                        "IPv4"
                    }
                    .into(),
                ),
                (v.address.clone(), v.scope().into()),
                (
                    remote.to_string(),
                    if remote_port.is_empty() {
                        String::new()
                    } else {
                        format!("Port {remote_port}")
                    },
                ),
            ];
            for (i, (primary, secondary)) in lines.iter().enumerate() {
                let width = widths[i + 2];
                p.label(primary, [a, y + 2., width - 14., 22.], 14, c.fg);
                p.label(secondary, [a, y + 23., width - 14., 19.], 12, c.sub);
                a += width;
            }
            let r = [x + w - 100., y + 8., 88., 30.];
            if s.can_stop() {
                p.fill(r, 7., c.soft, true);
                p.center("Stop app…", r, -13, c.warn)
            } else {
                p.center("Details", r, 13, c.sub)
            }
        }
        self.tools.shown = shown;
        if len == 0 {
            p.center(
                if self.s.ports_ok {
                    "No matching ports"
                } else {
                    "Not available"
                },
                [x, top, w, 76.],
                15,
                c.sub,
            )
        }
        self.bar(p, x + w, top, n, len, offset);
        self.scroll_max = len.saturating_sub(n);
        self.view.offset = offset;
        p.label(
            &format!(
                "{len} endpoints    ·    Select a row for details    ·    Search :3000 or pid:1234"
            ),
            [x, p.h - 41., w, 34.],
            12,
            c.sub,
        );
    }
    fn port_detail(&mut self, p: &mut Paint, x: f32, w: f32) {
        let c = p.c;
        let Some(s) = self.tools.selection.clone() else {
            return;
        };
        let v = &s.port;
        self.btn(
            p,
            Hit::Tool(Tool::Return),
            [x, 80., 125., 35.],
            "‹   All ports",
            true,
        );
        p.process_title(&s.name, v.pid, [x + 145., 77., w - 149., 40.]);
        p.fill([x, 130., w, 172.], 12., c.panel, true);
        for (i, (title, value)) in [
            ("Local endpoint", v.endpoint()),
            ("Binding", v.scope().to_string()),
            ("Protocol", format!("{}   ·   {}", v.protocol, v.state)),
            (
                "Remote endpoint",
                if v.remote.is_empty() {
                    "—".into()
                } else {
                    v.remote.clone()
                },
            ),
        ]
        .iter()
        .enumerate()
        {
            let y = 140. + 38. * i as f32;
            p.label(title, [x + 18., y, 142., 38.], 13, c.sub);
            p.label(value, [x + 164., y, w - 182., 38.], 14, c.fg);
        }
        let alive = self.s.processes.iter().any(|p| p.key == s.key) && self.s.ports.contains(v);
        let note = if self.tools.stopping {
            "Checking ownership and waiting for the socket to close…"
        } else if self.demo {
            "Demo only. No application can be stopped."
        } else if !s.can_stop() {
            "Stop is available for accessible TCP listeners and bound UDP sockets."
        } else if !alive {
            "The selected endpoint is no longer owned by this process."
        } else {
            "Stopping this process closes all its connections and can interrupt other work."
        };
        p.label(note, [x + 4., 309., w - 8., 36.], 13, c.sub);
        if alive && s.can_stop() && !self.tools.stopping && !self.demo {
            for (j, (title, action)) in [
                ("Ask app to close", endpoint::Stop::Close),
                ("End process", endpoint::Stop::End),
            ]
            .into_iter()
            .enumerate()
            {
                let r = [x + j as f32 * 167., 355., 156., 36.];
                p.fill(r, 8., c.panel, true);
                self.area(p, Hit::Tool(Tool::Stop(action)), r, false);
                p.center(title, r, -13, if j == 0 { c.fg } else { c.red })
            }
            p.label(
                "For a headless development server, End process stops the selected PID.",
                [x, 398., w, 31.],
                12,
                c.sub,
            );
        }
    }
    fn stop_port(&mut self, h: HWND, action: endpoint::Stop) {
        let Some(s) = self.tools.selection.clone() else {
            return;
        };
        if self.demo || self.tools.stopping || !s.can_stop() {
            return;
        }
        let verb = if action == endpoint::Stop::End {
            "End this process immediately"
        } else {
            "Ask this application to close all its windows"
        };
        if !confirm(
            h,
            &format!(
                "{verb}?\n\n{} (PID {})\n{} {}\n\nAll connections owned by this process will be affected. Unsaved work may be lost.",
                s.name,
                s.key.pid,
                s.port.protocol,
                s.port.endpoint()
            ),
        ) {
            return;
        }
        self.tools.stopping = true;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = endpoint::stop_owner(&s.port, s.key, action);
            let _ = tx.send(Event::PortResult(result));
        });
    }
}
