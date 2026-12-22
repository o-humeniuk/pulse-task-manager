use super::*;
#[derive(Default)]
pub(super) struct Linux {
    pub busy: bool,
    pub listed: Option<Result<Vec<String>, String>>,
    pub at: Option<Instant>,
}
impl App {
    pub(super) fn list_linux(&mut self) {
        if self.linux.busy {
            return;
        }
        self.linux.busy = true;
        let tx = self.tx.clone();
        let demo = self.demo;
        thread::spawn(move || {
            let result = if demo {
                Ok(vec![
                    "Ubuntu-24.04".into(),
                    "Debian".into(),
                    "docker-desktop".into(),
                ])
            } else {
                wsl::running()
            };
            let _ = tx.send(Event::Wsl(result));
        });
    }
    pub(super) fn linux_page(&mut self, p: &mut Paint, x: f32, w: f32) {
        let c = p.c;
        let button = [x + w - 176., 78., 176., 34.];
        if self.linux.busy {
            p.center("Reading WSL…", button, 14, c.sub)
        } else {
            self.btn(
                p,
                Hit::ListWsl,
                button,
                if self.linux.at.is_some() {
                    "Refresh distributions"
                } else {
                    "List running distros"
                },
                true,
            )
        }
        let hosts: Vec<_> = self
            .s
            .processes
            .iter()
            .filter(|p| state::diagnostics::workload(&p.name) == Some("WSL"))
            .cloned()
            .collect();
        let cpu = hosts.iter().filter_map(|p| p.cpu).reduce(|a, b| a + b);
        let mem = hosts.iter().filter_map(|p| p.memory).reduce(|a, b| a + b);
        let complete =
            !hosts.is_empty() && hosts.iter().all(|p| p.cpu.is_some() && p.memory.is_some());
        let third = (w - 24.) / 3.;
        for (j, (title, value)) in [
            ("Host CPU", percent(cpu)),
            ("Working set", bytes(mem, false)),
            ("WSL processes", hosts.len().to_string()),
        ]
        .into_iter()
        .enumerate()
        {
            let a = x + j as f32 * (third + 12.);
            p.fill([a, 129., third, 86.], 11., c.panel, true);
            p.label(title, [a + 15., 139., third - 30., 24.], -14, c.sub);
            p.label(
                if value == "—" {
                    "Not available"
                } else {
                    &value
                },
                [a + 15., 163., third - 30., 39.],
                22,
                c.fg,
            )
        }
        p.label(
            if complete {
                "Host totals can include Docker and multiple Linux distributions."
            } else {
                "Only readable WSL host values are summed. Shared VM usage may be missing."
            },
            [x + 2., 220., w - 4., 40.],
            14,
            if complete { c.sub } else { c.warn },
        );
        let left = (w - 14.) * 0.59;
        let right = w - left - 14.;
        let a = x + left + 14.;
        let n = ((p.h - 369.) / 58.).floor().max(1.) as usize;
        for (a, width, label) in [
            (x, left, "Windows processes"),
            (a, right, "Running distributions"),
        ] {
            p.fill([a, 264., width, p.h - 309.], 11., c.panel, true);
            p.label(label, [a + 16., 273., width - 32., 35.], 16, c.fg);
        }
        let names = self
            .linux
            .listed
            .as_ref()
            .and_then(|x| x.as_ref().ok())
            .cloned()
            .unwrap_or_default();
        self.scroll_max = hosts.len().max(names.len()).saturating_sub(n);
        self.view.offset = self.view.offset.min(self.scroll_max);
        for (j, v) in hosts
            .iter()
            .skip(self.view.offset.min(hosts.len().saturating_sub(n)))
            .take(n)
            .enumerate()
        {
            let b = 317. + 58. * j as f32;
            p.line((x + 8., b), (x + left - 8., b), c.edge, 0.8);
            self.area(
                p,
                Hit::Row(v.key),
                [x + 6., b + 2., left - 12., 54.],
                self.selected == Some(v.key),
            );
            p.label(&v.name, [x + 16., b + 4., left - 172., 25.], 15, c.fg);
            p.label(
                &format!("PID {}", v.key.pid),
                [x + 16., b + 29., left - 172., 23.],
                14,
                c.sub,
            );
            p.num(
                &percent(v.cpu),
                [x + left - 152., b + 4., 135., 25.],
                15,
                c.fg,
            );
            p.num(
                &bytes(v.memory, false),
                [x + left - 152., b + 29., 135., 23.],
                14,
                c.sub,
            )
        }
        if hosts.is_empty() {
            p.center("No WSL host detected", [x, 322., left, 56.], 15, c.sub)
        }
        for (j, v) in names
            .iter()
            .skip(self.view.offset.min(names.len().saturating_sub(n)))
            .take(n)
            .enumerate()
        {
            let b = 317. + 58. * j as f32;
            p.line((a + 8., b), (a + right - 8., b), c.edge, 0.8);
            p.label(v, [a + 16., b, right - 32., 58.], 15, c.fg);
        }
        if names.is_empty() {
            let note = match &self.linux.listed {
                Some(Ok(_)) => "None running",
                Some(Err(_)) => "Not available",
                None => "Select List running distros",
            };
            p.center(note, [a + 4., 322., right - 8., 52.], 15, c.sub);
        }
        if !self.quick_info(p, x, w) {
            let age = self
                .linux
                .at
                .map(|t| format!("Listed {} s ago", t.elapsed().as_secs()))
                .unwrap_or_default();
            p.label(
                "Distributions are listed on demand. No Linux command is run.",
                [x, p.h - 40., w - 190., 32.],
                14,
                c.sub,
            );
            p.num(&age, [x + w - 177., p.h - 40., 176., 32.], 13, c.sub)
        }
    }
}
