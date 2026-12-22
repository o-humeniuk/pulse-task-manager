use super::*;
use telemetry::docker::{Container, snapshot};
#[derive(Default)]
pub(super) struct Containers {
    pub busy: bool,
    rows: Vec<Container>,
    error: Option<String>,
    time: Option<Instant>,
    sort: usize,
    reverse: bool,
}
fn amount(s: &str) -> Option<f64> {
    let part = s.split('/').next()?.trim();
    let i = part
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(part.len());
    let n = part[..i].parse::<f64>().ok()?;
    Some(
        n * match &part[i..] {
            "" | "B" => 1.,
            "kB" | "KB" => 1e3,
            "MB" => 1e6,
            "GB" => 1e9,
            "TB" => 1e12,
            "KiB" => 1024.,
            "MiB" => MIB,
            "GiB" => 1024. * MIB,
            "TiB" => MIB * MIB,
            _ => return None,
        },
    )
}
impl Containers {
    pub fn receive(&mut self, result: Result<Vec<Container>, String>) {
        self.busy = false;
        self.time = Some(Instant::now());
        self.rows.clear();
        self.error = None;
        match result {
            Ok(v) => {
                self.rows = v;
                self.order()
            }
            Err(e) => self.error = Some(e),
        }
    }
    fn order(&mut self) {
        let col = self.sort;
        let desc = self.reverse;
        let get = |v: &Container| match col {
            1 => Some(v.cpu),
            2 => amount(&v.memory),
            3 => amount(&v.net),
            4 => amount(&v.io),
            _ => v.pids.parse().ok(),
        };
        self.rows.sort_by(|a, b| {
            let order = if col == 0 {
                a.name.cmp(&b.name)
            } else {
                get(a)
                    .partial_cmp(&get(b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            };
            if desc { order.reverse() } else { order }
        })
    }
}
impl App {
    pub(super) fn snapshot(&mut self) {
        if self.containers.busy {
            return;
        }
        let tx = self.tx.clone();
        let demo = self.demo;
        if self.containers.time.is_none() {
            self.containers.sort = 1;
            self.containers.reverse = true
        }
        self.containers.busy = true;
        self.view.offset = 0;
        thread::spawn(move || {
            let result = if demo {
                Ok(["api", "database", "queue", "worker", "cache"]
                    .iter()
                    .enumerate()
                    .map(|(i, label)| Container {
                        id: format!("{:012x}", i * 491271 + 1903528),
                        name: format!("studio-{label}"),
                        cpu: 117. / (i + 1) as f64,
                        memory: format!("{}MiB / 2GiB", 180 + 39 * i),
                        net: format!("{}MB / 4MB", 12 + i),
                        io: format!("{}MB / 8MB", 2 * i),
                        pids: (i + 12).to_string(),
                    })
                    .collect())
            } else {
                snapshot()
            };
            let _ = tx.send(Event::Docker(result));
        });
    }
    pub(super) fn docker_sort(&mut self, i: usize) {
        let d = &mut self.containers;
        d.reverse = if d.sort == i { !d.reverse } else { i != 0 };
        d.sort = i;
        d.order();
        self.view.offset = 0
    }
    pub(super) fn docker_page(&mut self, p: &mut Paint, x: f32, w: f32) {
        let c = p.c;
        let r = [x + w - 164., 78., 164., 34.];
        let d = &self.containers;
        if d.busy {
            p.center("Reading local engine…", r, -13, c.sub)
        } else {
            self.btn(
                p,
                Hit::Snapshot,
                r,
                if d.time.is_some() {
                    "Refresh snapshot"
                } else {
                    "Read local stats"
                },
                true,
            )
        }
        let d = &self.containers;
        p.fill([x, 130., w, 85.], 12., c.panel, true);
        p.label(
            if self.demo {
                "Docker   ·   Demo"
            } else {
                "Docker   ·   Local engine"
            },
            [x + 16., 139., w - 260., 30.],
            16,
            c.fg,
        );
        let age = match d.time {
            None => "On demand".into(),
            Some(_) if d.error.is_some() => "Not available".into(),
            Some(t) => format!(
                "{} containers   ·   {} s ago",
                d.rows.len(),
                t.elapsed().as_secs()
            ),
        };
        p.num(&age, [x + w - 256., 139., 240., 30.], 13, c.sub);
        p.label("Read-only snapshot over a local named pipe. Pulse does not start Docker or change containers.",[x+16.,171.,w-32.,28.],13,c.sub);
        if d.rows.is_empty() {
            let msg = if d.busy {
                "Waiting for the Docker CLI…"
            } else if let Some(err) = &d.error {
                err
            } else if d.time.is_none() {
                "Choose Read local stats to check running containers."
            } else {
                "No running containers"
            };
            p.center(
                msg,
                [x + 12., 245., w - 24., 48.],
                15,
                if d.error.is_some() { c.warn } else { c.fg },
            );
            p.center(
                "Dev tools shows Windows-side Docker and WSL processes even without CLI access.",
                [x + 10., 297., w - 20., 32.],
                13,
                c.sub,
            );
            self.btn(
                p,
                Hit::Diag(diagnostics::Control::Tab(1)),
                [x + w / 2. - 88., 350., 176., 36.],
                "View host processes",
                true,
            );
            self.scroll_max = 0;
            return;
        }
        let widths = [w - 574., 86., 142., 132., 142., 72.];
        let y = 232.;
        let n = ((p.h - y - 92.) / 46.).floor().max(1.) as usize;
        p.fill([x, y, w, p.h - y - 44.], 11., c.panel, true);
        let mut a = x;
        for (i, title) in [
            "Container",
            "CPU",
            "RAM / limit",
            "RX / TX",
            "Read / write",
            "PIDs",
        ]
        .iter()
        .enumerate()
        {
            let arrow = if self.containers.sort != i {
                ""
            } else if self.containers.reverse {
                " ↓"
            } else {
                " ↑"
            };
            let r = [a + 2., y + 4., widths[i] - 4., 32.];
            self.area(p, Hit::DockerSort(i), r, false);
            p.center(&format!("{title}{arrow}"), r, -12, c.sub);
            a += widths[i];
        }
        let q = self.view.query.to_lowercase();
        let rows: Vec<_> = self
            .containers
            .rows
            .iter()
            .filter(|r| matches(&q, &r.name.to_lowercase()) || matches(&q, &r.id))
            .collect();
        self.scroll_max = rows.len().saturating_sub(n);
        self.view.offset = self.view.offset.min(self.scroll_max);
        for (j, v) in rows.iter().skip(self.view.offset).take(n).enumerate() {
            let t = y + 40. + 46. * j as f32;
            p.line((x + 1., t), (x + w - 1., t), c.edge, 0.7);
            p.label(&v.name, [x + 14., t + 2., widths[0] - 21., 22.], 14, c.fg);
            p.label(
                &v.id[..12],
                [x + 14., t + 23., widths[0] - 20., 19.],
                12,
                c.sub,
            );
            let mut a = x + widths[0];
            p.num(
                &percent(Some(v.cpu)),
                [a, t, widths[1] - 13., 46.],
                13,
                c.fg,
            );
            a += widths[1];
            for (i, text) in [&v.memory, &v.net, &v.io].iter().enumerate() {
                let (first, second) = text.split_once('/').unwrap_or((text, ""));
                let cell = widths[i + 2];
                p.num(first.trim(), [a, t + 2., cell - 20., 22.], 13, c.fg);
                p.num(second.trim(), [a, t + 23., cell - 20., 19.], 12, c.sub);
                a += cell;
            }
            p.num(&v.pids, [a, t, 58., 46.], 12, c.sub)
        }
        if rows.is_empty() {
            p.center("No matching containers", [x, y + 54., w, 66.], 14, c.sub)
        }
        self.bar(p, x + w, y + 40., n, rows.len(), self.view.offset);
        p.label(
            "CPU can exceed 100% across cores. Network and block I/O are cumulative totals.",
            [x, p.h - 40., w, 30.],
            12,
            c.sub,
        );
    }
}
#[test]
fn docker_sort_uses_units() {
    assert!(amount("1GiB / 12GiB") > amount("965MiB / 3GiB"));
    assert_eq!(amount("2kB / 2B"), Some(2000.));
}
