use telemetry::Key;

/// Selected table rows with the usual Ctrl and Shift behavior.
#[derive(Default)]
pub struct Picks<K = Key> {
    keys: Vec<K>,
    anchor: Option<K>,
}
impl<K: Clone + Default + PartialEq> Picks<K> {
    pub fn keys(&self) -> &[K] {
        &self.keys
    }
    pub fn contains(&self, key: &K) -> bool {
        self.keys.contains(key)
    }
    /// The selected row, if there is exactly one.
    pub fn single(&self) -> Option<&K> {
        match &self.keys[..] {
            [key] => Some(key),
            _ => None,
        }
    }
    pub fn clear(&mut self) {
        *self = Self::default()
    }
    pub fn retain(&mut self, live: impl Fn(&K) -> bool) {
        self.keys.retain(&live);
        self.anchor = self.anchor.take().filter(&live);
    }
    /// `order` lists every row of the table from top to bottom.
    pub fn click(&mut self, key: K, order: &[K], ctrl: bool, shift: bool) {
        let find = |key: &K| order.iter().position(|k| k == key);
        if shift
            && let Some(from) = self.anchor.as_ref().and_then(find)
            && let Some(to) = find(&key)
        {
            // Keep the anchor so another Shift+click can resize the range.
            if !ctrl {
                self.keys.clear()
            }
            for k in &order[from.min(to)..=from.max(to)] {
                if !self.keys.contains(k) {
                    self.keys.push(k.clone())
                }
            }
            return;
        }
        self.anchor = Some(key.clone());
        if !ctrl {
            self.keys = vec![key]
        } else if self.contains(&key) {
            self.keys.retain(|k| *k != key)
        } else {
            self.keys.push(key)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(pid: u32) -> Key {
        Key { pid, birth: 1 }
    }
    fn pids(p: &Picks) -> Vec<u32> {
        let mut v: Vec<_> = p.keys().iter().map(|k| k.pid).collect();
        v.sort();
        v
    }

    #[test]
    fn click_ctrl_and_shift() {
        let order: Vec<_> = (1..=9).map(k).collect();
        let mut p = Picks::<Key>::default();
        p.click(k(3), &order, false, false);
        assert_eq!(p.single(), Some(&k(3)));
        p.click(k(5), &order, false, true);
        assert_eq!(pids(&p), [3, 4, 5]);
        assert_eq!(p.single(), None);
        // The range turns around the same anchor.
        p.click(k(1), &order, false, true);
        assert_eq!(pids(&p), [1, 2, 3]);
        p.click(k(8), &order, true, false);
        p.click(k(2), &order, true, false);
        assert_eq!(pids(&p), [1, 3, 8]);
        p.click(k(8), &order, true, false);
        p.click(k(9), &order, true, true);
        assert_eq!(pids(&p), [1, 3, 8, 9]);
        p.click(k(4), &order, false, false);
        assert_eq!(pids(&p), [4]);
    }

    #[test]
    fn missing_anchor_falls_back_to_one_row() {
        let order: Vec<_> = (1..=4).map(k).collect();
        let mut p = Picks::<Key>::default();
        p.click(k(2), &order, false, true);
        assert_eq!(pids(&p), [2]);
        p.retain(|key| key.pid != 2);
        assert!(p.keys().is_empty());
        p.click(k(4), &order, false, true);
        assert_eq!(pids(&p), [4]);
        p.click(k(1), &order[..1], false, true);
        assert_eq!(pids(&p), [1]);
    }
}
