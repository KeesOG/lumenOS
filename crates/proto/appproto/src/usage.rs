//! What apps used, hour by hour (D152): appd keeps the [`Ledger`] and writes it down, the shell reads an app's part of
//! it ([`hours`]). Hours are whole hours since 1970 (UTC); the reader puts them in the owner's time.

use std::collections::BTreeMap;

/// Milliseconds in an hour.
const HOUR: u64 = 3_600_000;
/// How many hours are kept: the seven days shown, and the one they began in.
pub const KEPT: u32 = 8 * 24;
/// The most rows kept over all apps: past that the oldest hours go.
const MOST: usize = 8192;

/// What an app did in one hour, in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Use {
    /// On the screen.
    pub front: u64,
    /// Out of sight and running (never while it was paused).
    pub back: u64,
    /// Processor time in each of the two.
    pub front_cpu: u64,
    pub back_cpu: u64,
}

impl Use {
    pub fn add(&mut self, o: &Use) {
        self.front = self.front.saturating_add(o.front);
        self.back = self.back.saturating_add(o.back);
        self.front_cpu = self.front_cpu.saturating_add(o.front_cpu);
        self.back_cpu = self.back_cpu.saturating_add(o.back_cpu);
    }

    fn words(&self) -> String {
        format!("{} {} {} {}", self.front, self.back, self.front_cpu, self.back_cpu)
    }

    fn read<'a>(mut w: impl Iterator<Item = &'a str>) -> Option<Use> {
        let mut n = || w.next()?.parse::<u64>().ok();
        let u = Use { front: n()?, back: n()?, front_cpu: n()?, back_cpu: n()? };
        w.next().is_none().then_some(u)
    }
}

/// Every app's hours, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ledger(BTreeMap<(u32, String), Use>);

impl Ledger {
    /// App `id` ran for `ran` ms up to `now` (ms since 1970), seen or unseen, and used the processor for `cpu` ms: put
    /// in the hours it was in, the processor time in the same shares.
    pub fn ran(&mut self, id: &str, seen: bool, now: u64, ran: u64, cpu: u64) {
        let (mut end, mut left, mut cpu_left) = (now, ran.min(u64::from(KEPT).saturating_mul(HOUR)), cpu);
        loop {
            // An hour's last moment is the start of the next: it counts for the one that ends.
            let at = if left == 0 { end } else { end.saturating_sub(1) };
            let hour = at.checked_div(HOUR).unwrap_or(0);
            let part = left.min(end.saturating_sub(hour.saturating_mul(HOUR)));
            let rest = left.saturating_sub(part);
            // The hour it started in takes what the shares' rounding left.
            let used = match rest {
                0 => cpu_left,
                _ => cpu_left.saturating_mul(part).checked_div(left).unwrap_or(0),
            };
            let u = match seen {
                true => Use { front: part, front_cpu: used, ..Use::default() },
                false => Use { back: part, back_cpu: used, ..Use::default() },
            };
            if let (Ok(hour), true) = (u32::try_from(hour), u != Use::default()) {
                self.0.entry((hour, id.to_string())).or_default().add(&u);
            }
            (end, left, cpu_left) = (end.saturating_sub(part), rest, cpu_left.saturating_sub(used));
            if left == 0 || part == 0 {
                break;
            }
        }
        self.trim(now);
    }

    /// Drops what is older than is kept, or from a time that is not yet (the clock was wrong then).
    fn trim(&mut self, now: u64) {
        let hour = u32::try_from(now.checked_div(HOUR).unwrap_or(0)).unwrap_or(u32::MAX);
        // Kept by the hour: only what goes is looked at.
        while self.0.first_key_value().is_some_and(|(k, _)| k.0 <= hour.saturating_sub(KEPT)) || self.0.len() > MOST {
            self.0.pop_first();
        }
        while self.0.last_key_value().is_some_and(|(k, _)| k.0 > hour.saturating_add(1)) {
            self.0.pop_last();
        }
    }

    /// The app is gone: so is what is known of it.
    pub fn forget(&mut self, id: &str) {
        self.0.retain(|k, _| k.1 != id);
    }

    /// Each app's hours as [`hours`] reads them, by its id.
    pub fn by_app(&self) -> BTreeMap<&str, String> {
        let mut all: BTreeMap<&str, String> = BTreeMap::new();
        for ((hour, id), u) in &self.0 {
            all.entry(id).or_default().push_str(&format!("{hour} {}\n", u.words()));
        }
        all
    }

    /// The file: a line per app and hour.
    pub fn text(&self) -> String {
        self.0.iter().map(|((h, id), u)| format!("{id} {h} {}\n", u.words())).collect()
    }

    /// Reads the file. A line that does not read is left out: a hole in the record, no more. `known`: the apps there
    /// are.
    pub fn read(text: &str, known: impl Fn(&str) -> bool) -> Ledger {
        let row = |l: &str| {
            let mut w = l.split(' ');
            let id = w.next().filter(|id| known(id))?.to_string();
            let hour = w.next()?.parse().ok()?;
            Some(((hour, id), Use::read(w)?))
        };
        Ledger(text.lines().take(MOST).filter_map(row).collect())
    }
}

/// An app's hours from appd's words for them: a line that does not read is left out.
pub fn hours(text: &str) -> Vec<(u32, Use)> {
    let row = |l: &str| {
        let mut w = l.split(' ');
        Some((w.next()?.parse().ok()?, Use::read(w)?))
    };
    text.lines().take(usize::try_from(KEPT).unwrap_or(0)).filter_map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Ledger {
        fn of(&self, id: &str) -> String {
            self.by_app().remove(id).unwrap_or_default()
        }
    }

    #[test]
    fn a_run_is_split_over_the_hours_it_was_in() {
        let mut l = Ledger::default();
        let t = 1000 * HOUR;
        // From 20 minutes before the hour to 10 after: 30 minutes, 900 ms of processor.
        l.ran("a.b", false, t + HOUR / 6, HOUR / 2, 900);
        let h = hours(&l.of("a.b"));
        assert_eq!(
            h.iter().map(|x| (x.0, x.1.back, x.1.back_cpu)).collect::<Vec<_>>(),
            [(999, HOUR / 3, 600), (1000, HOUR / 6, 300)]
        );
        // Ending on the hour: all of it in the hour that ended. Seen time is kept apart.
        l.ran("a.b", true, t, 5000, 70);
        assert_eq!(hours(&l.of("a.b"))[0].1, Use { front: 5000, back: HOUR / 3, front_cpu: 70, back_cpu: 600 });
        // Nothing ran, nothing kept; processor time in no time at all is not lost.
        l.ran("c.d", true, t, 0, 0);
        assert_eq!(l.of("c.d"), "");
        l.ran("c.d", true, t, 0, 10);
        assert_eq!(hours(&l.of("c.d")), [(1000, Use { front_cpu: 10, ..Use::default() })]);
    }

    #[test]
    fn old_hours_and_hours_to_come_go() {
        let mut l = Ledger::default();
        l.ran("a.b", true, 1000 * HOUR, 1000, 1);
        l.ran("a.b", true, (1000 + u64::from(KEPT)) * HOUR, 1000, 1);
        assert_eq!(hours(&l.of("a.b")).len(), 1);
        l.ran("a.b", true, 500 * HOUR, 1000, 1); // the clock went back
        assert_eq!(hours(&l.of("a.b")).iter().map(|h| h.0).collect::<Vec<_>>(), [499]);
        // Absurd values neither loop nor overflow.
        l.ran("a.b", false, u64::MAX, u64::MAX, u64::MAX);
        l.ran("a.b", false, 0, u64::MAX, u64::MAX);
        l.forget("a.b");
        assert_eq!(l, Ledger::default());
    }

    #[test]
    fn the_file_reads_back_and_broken_lines_are_left_out() {
        let mut l = Ledger::default();
        l.ran("a.b", true, 1000 * HOUR + 7000, 5000, 70);
        l.ran("c.d", false, 1000 * HOUR + 9000, 4000, 20);
        assert_eq!(Ledger::read(&l.text(), |_| true), l);
        assert_eq!(Ledger::read(&l.text(), |id| id == "a.b").of("c.d"), "", "an app that is gone");
        let bad = "a.b\na.b 5\na.b x 1 2 3 4\na.b 5 1 2 3\na.b 5 1 2 3 4 5\na.b 5 -1 2 3 4\n\n\u{0} 1 1 1 1 1\n";
        assert_eq!(Ledger::read(bad, |id| id == "a.b"), Ledger::default());
        assert_eq!(hours("5 1 2 3 4\nx\n5 1\n"), [(5, Use { front: 1, back: 2, front_cpu: 3, back_cpu: 4 })]);
    }
}
