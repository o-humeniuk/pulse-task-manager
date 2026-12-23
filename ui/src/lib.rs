mod containers;
mod linux;
use linux::Linux;
mod diagnostics;
mod instance;
mod paint;
use containers::Containers;
use diagnostics::{Control, Diagnostics};
mod tools;
use tools::{Tool, Tools};
mod performance;
use telemetry::history::Archive;
mod screens;
use paint::*;
use state::*;
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use telemetry::*;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
};
#[derive(Clone, Copy, PartialEq)]
enum Hit {
    ListWsl,
    RefreshInspector,
    ToggleDiagnostics,
    Snapshot,
    DockerSort(usize),
    Diag(Control),
    Tool(Tool),
    Page(usize),
    Theme(Theme),
    Limit(power::Source, u32),
    Search,
    Run,
    Pin,
    Min,
    Max,
    Close,
    Filter(usize),
    Mode(bool),
    Fold(Key),
    FoldAll,
    Sort(usize),
    Row(Key),
    Tab(usize),
    Back,
    Action(Action, bool),
    Member(Key),
    Clear,
    Range(usize),
}
enum Event {
    Wsl(Result<Vec<String>, String>),
    PortResult(Result<String, String>),
    Docker(Result<Vec<docker::Container>, String>),
    Found(String, Result<Vec<(Key, String)>, String>),
    Details(Key, Details),
    Notice(String),
    Power(Result<power::Limits, String>),
    Archive(Box<Archive>),
}
#[derive(Default)]
struct Inspector {
    key: Key,
    details: Details,
    tab: usize,
    scroll: usize,
}
struct App {
    linux: Linux,
    containers: Containers,
    diag: Diagnostics,
    tools: Tools,
    theme: Theme,
    page: usize,
    last_page: usize,
    view: View,
    s: Sample,
    hist: History,
    ins: Option<Inspector>,
    picks: Picks,
    /// Rows of the visible table with the processes each one stands for.
    order: Vec<(Key, Vec<Key>)>,
    tap: Option<(Key, Instant, Point)>,
    hits: Vec<(Rect, Hit)>,
    mouse: Point,
    focus: bool,
    run: bool,
    input: String,
    pin: bool,
    demo: bool,
    notice: String,
    until: Instant,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    latest: Arc<Mutex<Option<Sample>>>,
    painter: Option<Paint>,
    scroll_max: usize,
    archive: Archive,
    range: usize,
    /// Windows CPU limits for the Settings page. Empty until the first read returns.
    power: Option<Result<power::Limits, String>>,
}
fn demo_sample(n: f64) -> Sample {
    let mut s = Sample {
        pressure: pressure::Pressure {
            queue: Some((2. + n.sin()).round()),
            commit: Some(62. + 4. * n.cos()),
            pages: Some(46. + 35. * n.sin()),
            latency: Some(4. + 3. * n.sin()),
            busy: Some(42. + 28. * n.cos()),
            handles: Some(83142.),
        },
        total: 16384. * MIB,
        used: (8000. + 1000. * n.sin()) * MIB,
        cpu: Some(25. + 15. * n.sin()),
        disk: Some((10. + 9. * n.cos()) * MIB),
        net: Some((5. + 4. * n.sin()) * MIB),
        ..Default::default()
    };
    for i in 1..90 {
        let v = (n + i as f64).sin() + 1.;
        if i <= 6 {
            s.ports.push(Port {
                pid: i + 100,
                protocol: if i == 3 { "UDP" } else { "TCP" }.into(),
                number: [5173, 3000, 5353, 8080, 5432, 443][i as usize - 1],
                address: if i == 5 {
                    "::1"
                } else if i == 3 {
                    "0.0.0.0"
                } else {
                    "127.0.0.1"
                }
                .into(),
                state: if i == 3 { "Bound" } else { "Listen" }.into(),
                remote: String::new(),
            });
            s.ports_ok = true
        }
        s.processes.push(Process {
            key: Key {
                pid: i + 100,
                birth: 1,
            },
            threads: 4 + i % 32,
            name: match i {
                1 => "rustc.exe".into(),
                2 => "node.exe".into(),
                3 => "VmmemWSL".into(),
                4 => "Code.exe".into(),
                5 => "postgres.exe".into(),
                6 => "com.docker.backend.exe".into(),
                7 => "cargo.exe".into(),
                8 => "dotnet.exe".into(),
                _ => format!("Studio {:02}.exe", i % 27),
            },
            label: match i {
                5 => "postgresql-x64-17".into(),
                6 => "com.docker.service".into(),
                _ => String::new(),
            },
            app: i % 4 == 0,
            system: i % 7 == 0,
            eco: i % 3 == 0,
            cpu: Some(v),
            gpu: Some(v * 2.),
            memory: Some(v * 120. * MIB),
            disk: Some(v * 10000.),
            net: Some(v * 1200.),
            ..Default::default()
        })
    }
    s
}
impl App {
    fn new() -> Self {
        let demo = std::env::args().any(|x| x == "--demo");
        let (tx, rx) = mpsc::channel();
        let latest = Arc::new(Mutex::new(None));
        let slot = latest.clone();
        let archive_tx = tx.clone();
        thread::spawn(move || {
            let mut sampler = (!demo).then(Sampler::default);
            let start = Instant::now();
            let mut archive = (!demo).then(Archive::default);
            if let Some(a) = &archive {
                let _ = archive_tx.send(Event::Archive(Box::new(a.clone())));
            }
            loop {
                let t = Instant::now();
                let s = if let Some(x) = &mut sampler {
                    x.read()
                } else {
                    demo_sample(start.elapsed().as_secs_f64())
                };
                if let Some(a) = &mut archive
                    && a.record(&s)
                {
                    let _ = archive_tx.send(Event::Archive(Box::new(a.clone())));
                }
                if let Ok(mut val) = slot.lock() {
                    *val = Some(s)
                }
                thread::sleep(Duration::from_secs(1).saturating_sub(t.elapsed()));
            }
        });
        Self {
            demo,
            tx,
            rx,
            latest,
            theme: Theme::Dark,
            last_page: 0,
            page: if std::env::args().any(|s| s == "--dev") {
                4
            } else {
                0
            },
            view: View::default(),
            s: Sample::default(),
            hist: History::default(),
            ins: None,
            picks: Picks::default(),
            order: vec![],
            tap: None,
            hits: vec![],
            mouse: (-1., -1.),
            focus: false,
            run: false,
            input: String::new(),
            pin: false,
            notice: String::new(),
            until: Instant::now(),
            painter: None,
            scroll_max: 0,
            tools: Tools::default(),
            containers: Containers::default(),
            linux: Linux::default(),
            diag: Diagnostics::default(),
            archive: Archive::empty(),
            range: 0,
            power: None,
        }
    }
    fn show(&mut self, message: impl Into<String>) {
        self.notice = message.into();
        self.until = Instant::now() + Duration::from_secs(5);
    }
    fn tick(&mut self) -> bool {
        let mut changed = false;
        if let Ok(mut guard) = self.latest.try_lock()
            && let Some(s) = guard.take()
        {
            self.diag.record(&s, self.page == 4);
            self.hist.push(std::mem::replace(&mut self.s, s));
            let live: std::collections::HashSet<_> =
                self.s.processes.iter().map(|p| p.key).collect();
            self.picks.retain(|k| live.contains(k));
            self.tools.prune(&self.s.ports);
            self.view.collapsed.retain(|k| live.contains(k));
            changed = true;
        }
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Event::Details(k, d) => {
                    if let Some(ins) = &mut self.ins
                        && k == ins.key
                    {
                        ins.details = d
                    }
                }
                Event::PortResult(r) => {
                    self.tools.stopping = false;
                    self.show(r.unwrap_or_else(|e| e))
                }
                Event::Notice(m) => self.show(m),
                Event::Power(result) => self.power = Some(result),
                Event::Wsl(result) => {
                    self.linux.busy = false;
                    self.linux.at = Some(Instant::now());
                    self.linux.listed = Some(result)
                }
                Event::Archive(a) => self.archive = *a,
                Event::Found(path, result) => self.found(path, result),
                Event::Docker(result) => self.containers.receive(result),
            }
            changed = true;
        }
        changed
    }
    fn inspect(&mut self, k: Key) {
        self.ins = Some(Inspector {
            key: k,
            ..Default::default()
        });
        if self.demo {
            return;
        }
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(Event::Details(k, inspect(k)));
        });
    }
    fn execute(&mut self, h: HWND, a: Action, tree: bool) {
        if self.demo {
            self.show("Actions are disabled in demo mode");
            return;
        }
        let Some(i) = &self.ins else { return };
        let Some(p) = self.s.processes.iter().find(|p| p.key == i.key) else {
            self.show("Process has exited");
            return;
        };
        let keys = if tree {
            children(&self.s.processes, i.key)
        } else {
            vec![i.key]
        };
        let label = match a {
            Action::End if tree => format!("End tree ({} processes)", keys.len()),
            Action::End => "End process".into(),
            Action::Priority(_) => "Change priority".into(),
            Action::Affinity(_) => "Change CPU affinity".into(),
            Action::Efficiency(_) => "Change efficiency mode".into(),
        };
        let detail = if a == Action::End {
            "\n\nUnsaved work may be lost."
        } else {
            ""
        };
        if !confirm(
            h,
            &format!("{label} for {} (PID {})?{detail}", p.name, p.key.pid),
        ) {
            return;
        }
        let tx = self.tx.clone();
        let key = i.key;
        thread::spawn(move || {
            let result = apply(&keys, a);
            if result.is_ok() && a != Action::End {
                let _ = tx.send(Event::Details(key, inspect(key)));
            }
            let _ = tx.send(Event::Notice(
                result.err().unwrap_or_else(|| "Action completed".into()),
            ));
        });
    }
    /// Ends the selected rows. A grouped row stands for all its processes.
    fn end_picked(&mut self, h: HWND) {
        // A selected row that is no longer listed must not be ended unseen.
        let mut lines = vec![];
        let mut keys = vec![];
        for (key, members) in &self.order {
            if !self.picks.contains(key) {
                continue;
            }
            let Some(p) = self.s.processes.iter().find(|p| p.key == *key) else {
                continue;
            };
            lines.push(if members.len() > 1 {
                format!("{}  ×{}", p.name, members.len())
            } else if p.label.is_empty() {
                format!("{} (PID {})", p.name, key.pid)
            } else {
                format!("{} (PID {})  ·  {}", p.name, key.pid, p.label)
            });
            keys.extend(members);
        }
        self.end_all(h, lines, keys)
    }
    fn end_all(&mut self, h: HWND, mut lines: Vec<String>, keys: Vec<Key>) {
        if keys.is_empty() {
            return;
        }
        if self.demo {
            self.show("Actions are disabled in demo mode");
            return;
        }
        let hidden = lines.len().saturating_sub(12);
        lines.truncate(12);
        if hidden > 0 {
            lines.push(format!("and {hidden} more"));
        }
        let title = if keys.len() == 1 {
            "End this process?".into()
        } else {
            format!("End {} processes?", keys.len())
        };
        if !confirm(
            h,
            &format!(
                "{title}\n\n{}\n\nUnsaved work may be lost.",
                lines.join("\n")
            ),
        ) {
            return;
        }
        let tx = self.tx.clone();
        thread::spawn(move || {
            let message = match apply(&keys, Action::End) {
                Ok(()) if keys.len() == 1 => "Process ended".into(),
                Ok(()) => format!("{} processes ended", keys.len()),
                Err(e) => e,
            };
            let _ = tx.send(Event::Notice(message));
        });
    }
    fn hit(&self) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|x| inside(x.0, self.mouse))
            .map(|x| x.1)
    }
    fn click(&mut self, h: HWND) {
        let act = self.hit();
        if !matches!(act, Some(Hit::Row(_))) {
            self.tap = None
        }
        if matches!(
            act,
            Some(
                Hit::Filter(_)
                    | Hit::Mode(_)
                    | Hit::Search
                    | Hit::Diag(Control::Tab(_))
                    | Hit::Diag(Control::ShowMore)
            )
        ) {
            self.unselect()
        }
        self.tools.editing = false;
        self.focus = false;
        if act != Some(Hit::Run) {
            self.run = false
        }
        let Some(act) = act else { return };
        match act {
            Hit::Diag(control) => self.control(control),
            Hit::Snapshot => self.snapshot(),
            Hit::ListWsl => self.list_linux(),
            Hit::DockerSort(n) => self.docker_sort(n),
            Hit::Page(n) => self.navigate(n),
            Hit::ToggleDiagnostics => self.toggle_diagnostics(),
            Hit::Theme(t) => self.theme = t,
            Hit::Limit(source, percent) => self.limit(source, percent),
            Hit::Tool(tool) => self.tool(h, tool),
            Hit::Range(n) => {
                self.range = n;
                self.view.offset = 0;
            }
            Hit::Search => {
                self.focus = true;
                self.ins = None;
                self.tools.editing = false;
                self.tools.files = false;
                self.tools.selection = None;
                if self.page != 2 && self.page != 4 {
                    self.page = 0
                }
            }
            Hit::Clear => {
                self.view.query.clear();
                self.view.offset = 0;
            }
            Hit::Run => {
                if self.demo {
                    self.show("Unavailable in demo mode")
                } else if self.run {
                    self.launch()
                } else {
                    self.run = true;
                    self.focus = true;
                    self.input.clear()
                }
            }
            Hit::Pin => unsafe {
                self.pin = !self.pin;
                SetWindowPos(
                    h,
                    if self.pin {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE,
                );
            },
            Hit::Min => unsafe {
                ShowWindow(h, SW_MINIMIZE);
            },
            Hit::Max => unsafe {
                ShowWindow(
                    h,
                    if IsZoomed(h) != 0 {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
            },
            Hit::Close => unsafe {
                PostMessageW(h, WM_CLOSE, 0, 0);
            },
            Hit::Filter(n) => {
                self.view.filter = n;
                self.view.offset = 0
            }
            Hit::Mode(pro) => {
                self.view.pro = pro;
                self.view.offset = 0
            }
            Hit::Fold(k) => self.fold(k),
            Hit::FoldAll => self.fold_all(),
            Hit::Sort(n) => self.view.sort(n),
            Hit::Back => self.ins = None,
            Hit::RefreshInspector => {
                if let Some(i) = &self.ins {
                    let (key, tab) = (i.key, i.tab);
                    self.inspect(key);
                    if let Some(i) = &mut self.ins {
                        i.tab = tab
                    }
                }
            }
            Hit::Row(k) => {
                let double = self
                    .tap
                    .take()
                    .is_some_and(|(last, time, at)| last == k && repeated(time, at, self.mouse));
                let (ctrl, shift) = modifiers();
                let order: Vec<_> = self.order.iter().map(|r| r.0).collect();
                self.picks.click(k, &order, ctrl, shift);
                if ctrl || shift {
                    return;
                }
                if double {
                    self.inspect(k)
                } else {
                    self.tap = Some((k, Instant::now(), self.mouse))
                }
            }
            Hit::Member(k) => self.inspect(k),
            Hit::Tab(n) => {
                if let Some(i) = &mut self.ins {
                    i.tab = n;
                    i.scroll = 0
                }
            }
            Hit::Action(a, tree) => self.execute(h, a, tree),
        }
    }
    fn launch(&mut self) {
        let cmd = self.input.trim().trim_matches('"').to_owned();
        self.run = false;
        self.focus = false;
        if cmd.is_empty() || self.demo {
            return;
        }
        let tx = self.tx.clone();
        thread::spawn(move || unsafe {
            if ShellExecuteW(
                null_mut(),
                wide("open").as_ptr(),
                wide(&cmd).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            ) as usize
                <= 32
            {
                let _ = tx.send(Event::Notice("Could not open this application".into()));
            }
        });
    }
    fn fold(&mut self, key: Key) {
        if !self.view.collapsed.remove(&key) {
            self.view.collapsed.insert(key);
        }
        self.drop_hidden()
    }
    fn fold_all(&mut self) {
        let open: Vec<_> = self
            .view
            .rows(&self.s.processes)
            .iter()
            .filter(|r| r.parent && r.hidden == 0)
            .map(|r| r.p.key)
            .collect();
        if open.is_empty() {
            self.view.collapsed.clear()
        } else {
            self.view.collapsed.extend(open);
            self.view.offset = 0
        }
        self.drop_hidden()
    }
    /// Rows inside a collapsed branch must not stay selected unseen.
    fn drop_hidden(&mut self) {
        let rows = self.view.rows(&self.s.processes);
        self.picks.retain(|k| rows.iter().any(|r| r.p.key == *k))
    }
    /// Left collapses a branch or moves to its parent. Right expands it.
    fn fold_key(&mut self, open: bool) {
        let Some(key) = self.picks.single().copied() else {
            return;
        };
        let rows = self.view.rows(&self.s.processes);
        let Some(i) = rows.iter().position(|r| r.p.key == key) else {
            return;
        };
        let r = &rows[i];
        if r.parent && (r.hidden > 0) == open {
            self.fold(key)
        } else if !open && let Some(up) = rows[..i].iter().rposition(|v| v.depth < r.depth) {
            self.picks.click(rows[up].p.key, &[], false, false);
            self.view.offset = self.view.offset.min(up)
        }
    }
    fn unselect(&mut self) {
        self.picks.clear();
        self.tools.picks.clear();
    }
    fn navigate(&mut self, n: usize) {
        self.unselect();
        self.tap = None;
        self.tools.selection = None;
        if n == 4 {
            if self.page != 4 {
                self.last_page = self.page
            }
            self.diag.update(&self.s)
        }
        self.page = n;
        self.ins = None;
        self.run = false;
        self.focus = false;
        self.tools.editing = false;
        self.view.query.clear();
        self.view.offset = 0;
        if n == 3 {
            self.load_power()
        }
    }
    fn load_power(&mut self) {
        if self.demo {
            self.power = Some(Ok(power::Limits {
                plan: "Balanced".into(),
                ac: 100,
                dc: 99,
            }));
            return;
        }
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(Event::Power(power::read()));
        });
    }
    /// Sets the Windows maximum processor state. One more click reverts it, so no prompt.
    fn limit(&mut self, source: power::Source, percent: u32) {
        if self.demo {
            self.show("Actions are disabled in demo mode");
            return;
        }
        let tx = self.tx.clone();
        thread::spawn(move || {
            let message = match power::set(source, percent) {
                Ok(()) => format!("CPU limit set to {percent}% {}", source.label()),
                Err(e) => e,
            };
            let _ = tx.send(Event::Notice(message));
            // Read back so the card shows what Windows kept, also after a refusal.
            let _ = tx.send(Event::Power(power::read()));
        });
    }
    fn toggle_diagnostics(&mut self) {
        let next = if self.page == 4 { self.last_page } else { 4 };
        self.navigate(next)
    }
    fn key(&mut self, h: HWND, k: u16) {
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
        match k {
            VK_D if ctrl => self.toggle_diagnostics(),
            VK_ESCAPE if self.tools.selection.is_some() && !self.focus => {
                self.tools.selection = None
            }
            VK_ESCAPE => {
                if self.focus {
                    self.run = false;
                    self.focus = false
                } else {
                    self.ins = None;
                    self.unselect();
                }
            }
            VK_RETURN if !self.focus && self.ins.is_none() && self.picks.single().is_some() => {
                if let Some(k) = self.picks.single().copied() {
                    self.inspect(k)
                }
            }
            VK_DELETE if !self.focus => {
                if self.tools.selection.is_some() {
                    self.tool(h, Tool::Stop(endpoint::Stop::End))
                } else if self.ins.is_some() {
                    self.execute(h, Action::End, false)
                } else if self.page == 2 && !self.tools.files {
                    self.end_ports(h)
                } else {
                    self.end_picked(h)
                }
            }
            VK_RETURN if !self.focus && self.page == 2 && !self.tools.files => self.open_port(),
            VK_RETURN if self.run => self.launch(),
            VK_RETURN if self.focus && self.tools.editing => {
                self.focus = false;
                self.tools.editing = false;
                self.tool(h, Tool::Scan)
            }
            VK_RETURN => self.focus = false,
            VK_K if ctrl => {
                self.unselect();
                self.focus = true;
                self.run = false;
                self.ins = None;
                self.tools.editing = false;
                self.tools.files = false;
                self.tools.selection = None;
                if self.page != 2 && self.page != 4 {
                    self.page = 0
                }
            }
            VK_BACK if self.focus => {
                self.edit().pop();
                self.view.offset = 0;
            }
            VK_V if ctrl && self.focus => {
                if let Some(s) = clipboard(h) {
                    self.edit().push_str(&s);
                    self.view.offset = 0;
                }
            }
            VK_LEFT | VK_RIGHT
                if !self.focus
                    && self.page == 0
                    && self.view.pro
                    && self.view.query.trim().is_empty()
                    && self.ins.is_none() =>
            {
                self.fold_key(k == VK_RIGHT)
            }
            VK_DOWN => self.scroll(1),
            VK_UP => self.scroll(-1),
            VK_NEXT => self.scroll(10),
            VK_PRIOR => self.scroll(-10),
            _ => {}
        }
    }
    fn edit(&mut self) -> &mut String {
        if self.tools.editing {
            return self.path_input();
        }
        if self.run {
            &mut self.input
        } else {
            &mut self.view.query
        }
    }
    fn scroll(&mut self, n: isize) {
        let offset = if let Some(i) = &mut self.ins {
            &mut i.scroll
        } else {
            &mut self.view.offset
        };
        *offset = offset.saturating_add_signed(n).min(self.scroll_max);
    }
    fn draw(&mut self, h: HWND) {
        unsafe {
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            let dpi = GetDpiForWindow(h);
            let (w, ht) = (r.right as u32, r.bottom as u32);
            if w == 0 || ht == 0 {
                return;
            }
            let current = self
                .painter
                .take()
                .filter(|p| p.pixels == (w, ht) && p.dpi == dpi);
            if let Some(mut p) = current.or_else(|| {
                Paint::new(windows::Win32::Foundation::HWND(h), w, ht, dpi, self.theme).ok()
            }) {
                p.begin(self.theme);
                self.hits.clear();
                self.order.clear();
                self.screen(&mut p);
                if p.end() {
                    self.painter = Some(p)
                } else {
                    InvalidateRect(h, null(), 0);
                }
            }
        }
    }
}
fn clipboard(h: HWND) -> Option<String> {
    unsafe {
        use windows_sys::Win32::System::{DataExchange::*, Memory::*};
        if OpenClipboard(h) == 0 {
            return None;
        }
        let handle = GetClipboardData(13);
        let ptr = GlobalLock(handle) as *const u16;
        let out = if ptr.is_null() {
            None
        } else {
            let n = GlobalSize(handle).min(16384) / 2;
            let data = std::slice::from_raw_parts(ptr, n);
            let s =
                String::from_utf16_lossy(&data[..data.iter().position(|x| *x == 0).unwrap_or(n)]);
            GlobalUnlock(handle);
            Some(s)
        };
        CloseClipboard();
        out
    }
}
/// Whether Ctrl and Shift are held.
fn modifiers() -> (bool, bool) {
    let held = |key: u16| unsafe { GetKeyState(key as i32) } < 0;
    (held(VK_CONTROL), held(VK_SHIFT))
}
/// Whether a click follows the previous one closely enough for a double-click.
fn repeated(time: Instant, at: Point, now: Point) -> bool {
    time.elapsed().as_millis() < unsafe { GetDoubleClickTime() } as u128
        && (at.0 - now.0).abs() <= 6.
        && (at.1 - now.1).abs() <= 6.
}
fn confirm(h: HWND, msg: &str) -> bool {
    unsafe {
        MessageBoxW(
            h,
            wide(msg).as_ptr(),
            wide("Pulse").as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) == IDYES
    }
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
fn point(l: LPARAM, dpi: u32) -> Point {
    let f = 96. / dpi as f32;
    ((l as i16) as f32 * f, ((l >> 16) as i16) as f32 * f)
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_DESTROY => {
                PostQuitMessage(0);
                return 0;
            }
            WM_ERASEBKGND => return 1,
            WM_GETMINMAXINFO => {
                let mm = &mut *(l as *mut MINMAXINFO);
                let d = GetDpiForWindow(h) as i32;
                mm.ptMinTrackSize = POINT {
                    x: 940 * d / 96,
                    y: 560 * d / 96,
                };
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) != 0 {
                    let r = info.rcWork;
                    mm.ptMaxPosition = POINT {
                        x: r.left - info.rcMonitor.left,
                        y: r.top - info.rcMonitor.top,
                    };
                    mm.ptMaxSize = POINT {
                        x: r.right - r.left,
                        y: r.bottom - r.top,
                    };
                }
                return 0;
            }
            WM_NCCALCSIZE => return 0,
            WM_DPICHANGED => {
                let r = *(l as *const RECT);
                SetWindowPos(
                    h,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                return 0;
            }
            WM_NCHITTEST => {
                let mut r = RECT::default();
                GetWindowRect(h, &mut r);
                let x = l as i16 as i32 - r.left;
                let y = (l >> 16) as i16 as i32 - r.top;
                let right = r.right - r.left - x;
                let bottom = r.bottom - r.top - y;
                if IsZoomed(h) == 0 {
                    let edge = match (x < 6, right < 6, y < 6, bottom < 6) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, ..) => HTLEFT,
                        (_, true, ..) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ => 0,
                    };
                    if edge != 0 {
                        return edge as isize;
                    }
                }
                let d = GetDpiForWindow(h) as f32 / 96.;
                return if (y as f32) < 62. * d && (right as f32) > 490. * d {
                    HTCAPTION as isize
                } else {
                    HTCLIENT as isize
                };
            }
            _ => {}
        }
        let handled = APP.with(|cell| {
            let Ok(mut guard) = cell.try_borrow_mut() else {
                return false;
            };
            let Some(a) = guard.as_mut() else {
                return false;
            };
            match m {
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    BeginPaint(h, &mut ps);
                    a.draw(h);
                    EndPaint(h, &ps);
                    return true;
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN => {
                    let old = a.hit();
                    a.mouse = point(l, GetDpiForWindow(h));
                    if m == WM_MOUSEMOVE && a.page != 1 && old == a.hit() {
                        return true;
                    }
                    if m == WM_LBUTTONDOWN {
                        a.click(h)
                    }
                }
                WM_MOUSEWHEEL => a.scroll(-3 * ((w >> 16) as i16 as isize) / 120),
                WM_KEYDOWN
                    if w as u16 == VK_D
                        && (l & (1 << 30)) != 0
                        && GetKeyState(VK_CONTROL as i32) < 0 =>
                {
                    return true;
                }
                WM_KEYDOWN => a.key(h, w as u16),
                WM_CHAR if a.focus => {
                    if let Some(c) = char::from_u32(w as u32)
                        && !c.is_control()
                        && a.edit().len() < 1024
                    {
                        a.edit().push(c);
                        a.view.offset = 0;
                    }
                }
                WM_TIMER => {
                    if !a.tick() {
                        return true;
                    }
                }
                WM_SIZE => {}
                _ => return false,
            }
            InvalidateRect(h, null(), 0);
            true
        });
        if handled {
            0
        } else {
            DefWindowProcW(h, m, w, l)
        }
    }
}
pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let name = wide("PulseWindow");
        let Some(startup) = instance::Startup::acquire(&name) else {
            return;
        };
        let class = WNDCLASSW {
            hInstance: instance,
            hIcon: LoadIconW(instance, std::ptr::without_provenance::<u16>(1)),
            lpszClassName: name.as_ptr(),
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&class);
        let scale = GetDpiForSystem() as i32;
        let w = (1190 * scale / 96).min(GetSystemMetrics(SM_CXSCREEN) - 40);
        let ht = (760 * scale / 96).min(GetSystemMetrics(SM_CYSCREEN) - 80);
        let h = CreateWindowExW(
            0,
            name.as_ptr(),
            wide("Pulse").as_ptr(),
            WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU,
            (GetSystemMetrics(SM_CXSCREEN) - w) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - ht) / 2,
            w,
            ht,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            return;
        }
        APP.with(|a| a.replace(Some(App::new())));
        SetTimer(h, 1, 150, None);
        ShowWindow(h, SW_SHOW);
        drop(startup);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Drop Direct2D and DirectWrite resources before Windows begins thread teardown.
        APP.with(|a| a.replace(None));
    }
}
