use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet, VecDeque},
};
use telemetry::{Key, Process, Sample};
#[derive(Default, PartialEq, Debug, Clone, Copy)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}
pub const FILTERS: [&str; 5] = ["All", "Apps", "Background", "System", "High Usage"];
pub const PID_COLUMN: usize = 7;
pub const COLUMNS: [&str; 8] = [
    "Name", "Status", "CPU", "GPU", "Memory", "Disk I/O", "Network", "PID",
];
pub const MIB: f64 = 1048576.;
pub fn percent(v: Option<f64>) -> String {
    v.map_or("—".into(), |x| format!("{x:.1}%"))
}
pub fn bytes(v: Option<f64>, rate: bool) -> String {
    let Some(x) = v else { return "—".into() };
    let (n, u) = if x >= 1024. * MIB {
        (x / MIB / 1024., "GB")
    } else if x >= MIB {
        (x / MIB, "MB")
    } else if x >= 1024. {
        (x / 1024., "KB")
    } else {
        (x, "B")
    };
    let suffix = if rate { "/s" } else { "" };
    if n >= 100. || u == "B" {
        format!("{n:.0} {u}{suffix}")
    } else {
        format!("{n:.1} {u}{suffix}")
    }
}
pub fn usage(s: &Sample) -> Option<f64> {
    (s.total > 0.).then(|| 100. * s.used / s.total)
}
pub fn status(p: &Process) -> &'static str {
    if p.eco {
        "Eco"
    } else if p.system {
        "System"
    } else if p.app {
        "App"
    } else {
        "Background"
    }
}
pub fn children(ps: &[Process], key: Key) -> Vec<Key> {
    let mut list = vec![key];
    let mut idx = 0;
    while idx < list.len() {
        let parent = list[idx];
        for child in ps {
            if child.parent == parent.pid
                && parent.pid != 0
                && (child.key.birth == 0 || child.key.birth >= parent.birth)
                && !list.contains(&child.key)
            {
                list.push(child.key)
            }
        }
        idx += 1;
    }
    list
}
#[derive(Default, Clone)]
pub struct Row {
    pub p: Process,
    pub members: Vec<Key>,
    pub depth: usize,
    /// Whether the row has child processes in the tree.
    pub parent: bool,
    /// Descendants not listed because this row is collapsed.
    pub hidden: usize,
}
#[derive(Default)]
pub struct View {
    pub filter: usize,
    pub query: String,
    pub pro: bool,
    pub col: usize,
    pub reverse: bool,
    pub offset: usize,
    pub collapsed: HashSet<Key>,
}
fn add(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x + y),
        _ => a.or(b),
    }
}
/// Case-sensitive search over one field. Plain text matches anywhere. A pattern
/// with `*` must cover the whole field, so `80*` means "starts with 80".
pub fn matches(pattern: &str, text: &str) -> bool {
    let Some((first, rest)) = pattern.split_once('*') else {
        return text.contains(pattern);
    };
    let Some(mut text) = text.strip_prefix(first) else {
        return false;
    };
    let (middle, last) = rest.rsplit_once('*').unwrap_or(("", rest));
    for part in middle.split('*') {
        let Some(i) = text.find(part) else {
            return false;
        };
        text = &text[i + part.len()..];
    }
    text.ends_with(last)
}
/// Reads `:80`, `:80*` or `80*` as a local port pattern. A bare number stays
/// a general search because it can also be a PID or part of an address.
pub fn port_pattern(query: &str) -> Option<&str> {
    let digits = query.strip_prefix(':').unwrap_or(query);
    let valid = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit() || b == b'*');
    (valid && (digits.len() < query.len() || digits.contains('*'))).then_some(digits)
}
/// Without `*` the port must be equal to the pattern.
pub fn port_matches(pattern: &str, port: u16) -> bool {
    let port = port.to_string();
    if pattern.contains('*') {
        matches(pattern, &port)
    } else {
        pattern == port
    }
}
impl View {
    pub fn sort(&mut self, i: usize) {
        self.reverse = if self.col == i {
            !self.reverse
        } else {
            i > 1 && i != PID_COLUMN
        };
        self.col = i;
        self.offset = 0;
    }
    pub fn rows(&self, ps: &[Process]) -> Vec<Row> {
        let mut rows = vec![];
        let mut map = HashMap::<String, usize>::new();
        let q = self.query.trim().to_lowercase();
        for p in ps {
            let name = p.name.to_lowercase();
            if !matches(&q, &name) && !matches(&q, &p.key.pid.to_string()) {
                continue;
            }
            if !self.pro
                && let Some(&i) = map.get(&name)
            {
                let r: &mut Row = &mut rows[i];
                r.members.push(p.key);
                let t = &mut r.p;
                t.cpu = add(t.cpu, p.cpu);
                t.memory = add(t.memory, p.memory);
                t.gpu = add(t.gpu, p.gpu);
                t.disk = add(t.disk, p.disk);
                t.net = add(t.net, p.net);
                if p.app && !t.app {
                    t.key = p.key
                }
                t.app |= p.app;
                t.system &= p.system;
                t.eco &= p.eco;
                continue;
            }
            map.insert(name, rows.len());
            rows.push(Row {
                p: p.clone(),
                members: vec![p.key],
                ..Default::default()
            })
        }
        rows.retain(|r| {
            let p = &r.p;
            match self.filter {
                1 => p.app,
                2 => !p.app && !p.system,
                3 => p.system,
                4 => p.cpu >= Some(10.) || p.memory >= Some(512. * MIB) || p.gpu >= Some(20.),
                _ => true,
            }
        });
        rows.sort_by(|a, b| {
            // Groups have a count instead of a single PID. Keep them after individual rows.
            if self.col == PID_COLUMN && (a.members.len() > 1) != (b.members.len() > 1) {
                return a.members.len().cmp(&b.members.len());
            }
            let (a, b) = (&a.p, &b.p);
            let cmp = match self.col {
                0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                1 => status(a).cmp(status(b)),
                PID_COLUMN => a.key.pid.cmp(&b.key.pid),
                i => {
                    let get = |p: &Process| [p.cpu, p.gpu, p.memory, p.disk, p.net][i - 2];
                    let (x, y) = (get(a), get(b));
                    if x.is_none() != y.is_none() {
                        return y.is_some().cmp(&x.is_some());
                    }
                    x.partial_cmp(&y).unwrap_or(Ordering::Equal)
                }
            };
            (if self.reverse { cmp.reverse() } else { cmp }).then(a.key.pid.cmp(&b.key.pid))
        });
        if !self.pro {
            return rows;
        }
        let ids: HashMap<_, _> = rows.iter().map(|r| (r.p.key.pid, r.p.key.birth)).collect();
        let mut tree = HashMap::<u32, Vec<usize>>::new();
        let mut roots = vec![];
        for (i, r) in rows.iter().enumerate() {
            let p = &r.p;
            if p.parent != 0
                && ids
                    .get(&p.parent)
                    .is_some_and(|&t| t <= p.key.birth || p.key.birth == 0)
            {
                tree.entry(p.parent).or_default().push(i)
            } else {
                roots.push(i)
            }
        }
        // A search has to show matches inside collapsed branches too.
        let folding = q.is_empty();
        let mut ordered: Vec<Row> = vec![];
        let mut seen = HashSet::new();
        for i in roots.into_iter().chain(0..rows.len()) {
            let mut stack = vec![(i, 0, None::<usize>)];
            while let Some((j, depth, mut under)) = stack.pop() {
                if !seen.insert(j) {
                    continue;
                }
                let r = &mut rows[j];
                let kids = tree.get(&r.p.key.pid);
                if let Some(top) = under {
                    ordered[top].hidden += 1
                } else {
                    r.depth = depth;
                    r.parent = kids.is_some();
                    if folding && self.collapsed.contains(&r.p.key) {
                        under = Some(ordered.len())
                    }
                    ordered.push(r.clone());
                }
                if let Some(kids) = kids {
                    stack.extend(kids.iter().rev().map(|&k| (k, depth + 1, under)))
                }
            }
        }
        ordered
    }
}
#[derive(Default)]
pub struct History(pub VecDeque<Sample>);
impl History {
    pub fn push(&mut self, mut s: Sample) {
        s.processes = Vec::new();
        s.ports = Vec::new();
        if self.0.len() == 60 {
            self.0.pop_front();
        }
        self.0.push_back(s)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn p(pid: u32, parent: u32) -> Process {
        Process {
            name: "worker".into(),
            key: Key {
                pid,
                birth: pid as u64,
            },
            parent,
            cpu: Some(6.),
            ..Default::default()
        }
    }
    #[test]
    fn pid_sort_keeps_groups_last_in_both_directions() {
        let mut v = View::default();
        let mut one = p(10, 0);
        one.name = "first".into();
        let mut two = p(2, 0);
        two.name = "second".into();
        let processes = [one, two, p(1, 0), p(3, 0)];
        for expected in [[2, 10], [10, 2]] {
            v.sort(PID_COLUMN);
            let rows = v.rows(&processes);
            assert_eq!([rows[0].p.key.pid, rows[1].p.key.pid], expected);
            assert_eq!(rows[2].members.len(), 2);
        }
    }
    #[test]
    fn wildcard_covers_the_whole_field() {
        assert!(matches("", "java.exe"));
        assert!(matches("ava", "java.exe"));
        for ok in ["*", "java*", "*.exe", "j*a*exe", "**", "java.exe*"] {
            assert!(matches(ok, "java.exe"), "{ok}");
        }
        for bad in ["ava*", "*java", "java*x*exe", "java.exe*exe"] {
            assert!(!matches(bad, "java.exe"), "{bad}");
        }
        assert!(!matches("80*80", "80"));
    }
    #[test]
    fn port_patterns() {
        for (q, want) in [
            (":80", Some("80")),
            (":80*", Some("80*")),
            ("80*", Some("80*")),
            ("80", None),
            ("java*", None),
            ("80.77*", None),
            ("::1", None),
            (":", None),
            ("", None),
        ] {
            assert_eq!(port_pattern(q), want, "{q}");
        }
        for port in [80, 800, 8080, 8091] {
            assert!(port_matches("80*", port));
        }
        assert!(!port_matches("80*", 1800));
        assert!(port_matches("80", 80));
        assert!(!port_matches("80", 8080));
    }
    #[test]
    fn process_search_supports_wildcards() {
        let mut v = View {
            query: "JAVA*".into(),
            ..Default::default()
        };
        let mut java = p(4, 0);
        java.name = "java.exe".into();
        let mut other = p(8, 0);
        other.name = "notjava.exe".into();
        let all = [java, other];
        assert_eq!(v.rows(&all).len(), 1);
        v.query = "java".into();
        assert_eq!(v.rows(&all).len(), 2);
    }
    #[test]
    fn grouped_usage() {
        let v = View {
            filter: 4,
            ..Default::default()
        };
        let r = v.rows(&[p(1, 0), p(2, 1)]);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].p.cpu, Some(12.));
    }
    #[test]
    fn pid_reuse() {
        let a = p(4, 8);
        let b = p(8, 0);
        assert_eq!(children(&[a, b.clone()], b.key), [b.key]);
    }
    #[test]
    fn tree_orders_parents() {
        let v = View {
            pro: true,
            ..Default::default()
        };
        let r = v.rows(&[p(9, 3), p(3, 1), p(1, 0)]);
        assert_eq!(r[2].depth, 2);
        assert_eq!(r[0].p.key.pid, 1);
    }
    #[test]
    fn collapsed_branches_are_hidden_and_counted() {
        let all = [p(1, 0), p(3, 1), p(9, 3), p(10, 3), p(20, 0)];
        let mut v = View {
            pro: true,
            ..Default::default()
        };
        let list = |v: &View| -> Vec<_> {
            let rows = v.rows(&all);
            rows.iter()
                .map(|r| (r.p.key.pid, r.parent, r.hidden))
                .collect()
        };
        assert_eq!(list(&v).len(), 5);
        v.collapsed.insert(all[1].key);
        assert_eq!(list(&v), [(1, true, 0), (3, true, 2), (20, false, 0)]);
        // The outer branch counts everything below it.
        v.collapsed.insert(all[0].key);
        assert_eq!(list(&v), [(1, true, 3), (20, false, 0)]);
        v.query = "10".into();
        assert_eq!(list(&v), [(10, false, 0)]);
        v.query.clear();
        v.pro = false;
        assert!(v.rows(&all).iter().all(|r| r.hidden == 0));
    }
    #[test]
    fn bounded() {
        let mut h = History::default();
        for _ in 0..200 {
            h.push(Sample::default())
        }
        assert_eq!(h.0.len(), 60);
    }
}
pub mod diagnostics;
mod picks;
pub use picks::Picks;
