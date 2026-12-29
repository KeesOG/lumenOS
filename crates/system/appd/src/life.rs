//! The part of the app life cycle that is appd's (D139): which app was frozen when, and who is ended first when
//! memory runs low. Plain functions over what the kernel reports; the daemon acts on what they say.

use std::collections::HashMap;

/// An app appd started that has not been collected yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    /// The client that started it: it goes when that client goes.
    pub client: u64,
    /// Frozen: the number of that freeze (a lower one is longer ago).
    pub frozen: Option<u64>,
    /// Sent its end already.
    pub ending: bool,
    /// What it uses, as far as it is counted.
    pub meter: Meter,
}

/// How far an app's use is counted (D152).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meter {
    /// Out of sight.
    pub hidden: bool,
    /// Counted up to then (CLOCK_MONOTONIC, ms: it stands still while the phone sleeps, and so do apps).
    pub at: u64,
    /// The processor time counted, in ms.
    pub cpu: u64,
}

impl Meter {
    /// Counts on to `now`, the app having used `cpu` in all: (ms it ran, ms of processor) since the last count.
    pub fn count(&mut self, now: u64, cpu: u64) -> (u64, u64) {
        let new = (now.saturating_sub(self.at), cpu.saturating_sub(self.cpu));
        (self.at, self.cpu) = (now, self.cpu.max(cpu));
        new
    }
}

/// The processor time in ms a `/proc/<pid>/stat` line tells: all its threads, those that ended too. The name in it
/// is the program's to choose, so the fields are counted from the last `)`.
pub fn cpu(stat: &str) -> Option<u64> {
    let mut w = stat.rsplit_once(')')?.1.split_whitespace().skip(11);
    let ticks = w.next()?.parse::<u64>().ok()?.checked_add(w.next()?.parse().ok()?)?;
    // The kernel tells them in hundredths of a second to every program (USER_HZ).
    ticks.checked_mul(10)
}

impl Run {
    /// Its freeze's number, 0 when it runs.
    pub fn serial(&self) -> u64 {
        self.frozen.unwrap_or(0)
    }
}

/// The kernel's out-of-memory score adjustments: an app that runs, the newest frozen one, and the step to each
/// older one. Lumen's services stay at 0, so every app goes before any of them.
const RUNS: u32 = 700;
const FROZEN: u32 = 800;
const STEP: u32 = 25;
const MOST: u32 = 1000;

/// Free memory under this share of all of it is low (one part in this many).
const LOW: u64 = 10;

/// The frozen apps that are not ending, longest frozen first.
fn frozen(running: &HashMap<i32, Run>) -> Vec<(i32, u64)> {
    let mut f: Vec<(i32, u64)> =
        running.iter().filter(|(_, r)| !r.ending).filter_map(|(pid, r)| Some((*pid, r.frozen?))).collect();
    f.sort_by_key(|x| x.1);
    f
}

/// Each app's score: the kernel ends the highest first, so the apps not used for longest.
pub fn scores(running: &HashMap<i32, Run>) -> Vec<(i32, u32)> {
    let live = running.iter().filter(|(_, r)| !r.ending && r.frozen.is_none()).map(|(pid, _)| (*pid, RUNS));
    let age = frozen(running).into_iter().rev().zip(0u32..);
    live.chain(age.map(|((pid, _), n)| (pid, FROZEN.saturating_add(n.saturating_mul(STEP)).min(MOST)))).collect()
}

/// The freezes (by number) to end now: the longest frozen first, until `free` of `total` KiB, with what each app
/// holds (`held`, KiB) given back, is no longer low. Never an app that runs.
pub fn to_end(running: &HashMap<i32, Run>, mut free: u64, total: u64, held: impl Fn(i32) -> u64) -> Vec<u64> {
    let mut end = vec![];
    for (pid, serial) in frozen(running) {
        if free >= total / LOW {
            break;
        }
        free = free.saturating_add(held(pid));
        end.push(serial);
    }
    end
}

/// The value of `name` in a `/proc` text of `Name:   123 kB` lines.
pub fn kib(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|l| l.strip_prefix(name))?.split_whitespace().next()?.parse().ok()
}

/// Memory that can be had without ending anything, and all of it (KiB), from `/proc/meminfo`.
pub fn memory(meminfo: &str) -> Option<(u64, u64)> {
    Some((kib(meminfo, "MemAvailable:")?, kib(meminfo, "MemTotal:")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processor_time_is_read_whatever_the_program_is_called() {
        let stat = |name: &str| format!("71 ({name}) S 1 71 71 0 -1 4194560 100 0 0 0 12 3 0 0 20 0 1 0 99 1000 50\n");
        assert_eq!(cpu(&stat("main")), Some(150));
        assert_eq!(cpu(&stat("a) S 9 9 9 9 9 9 9 9 9 9 9 9 9 (b")), Some(150));
        for bad in ["", "71 (main", "71 (main) S 1 2", "71 (main) S 1 2 3 4 5 6 7 8 9 10 x 3", ")"] {
            assert_eq!(cpu(bad), None, "{bad:?}");
        }
        let mut m = Meter { at: 1000, ..Meter::default() };
        assert_eq!(m.count(1500, 40), (500, 40));
        assert_eq!(m.count(1400, 30), (0, 0), "never backwards");
        assert_eq!(m.cpu, 40);
    }

    fn apps(list: &[(i32, Option<u64>)]) -> HashMap<i32, Run> {
        let run =
            |f: Option<u64>| Run { id: "a.b.c".into(), client: 2, frozen: f, ending: false, meter: Meter::default() };
        list.iter().map(|(pid, f)| (*pid, run(*f))).collect()
    }

    #[test]
    fn an_app_starts_with_the_score_of_one_that_runs() {
        assert_eq!(crate::launch::APP_OOM_SCORE, RUNS.to_string().as_bytes());
    }

    #[test]
    fn the_longest_frozen_goes_first_and_a_running_app_last() {
        let mut a = apps(&[(10, None), (11, Some(7)), (12, Some(3)), (13, Some(9))]);
        let s: HashMap<i32, u32> = scores(&a).into_iter().collect();
        assert!(s[&12] > s[&11] && s[&11] > s[&13] && s[&13] > s[&10] && s[&10] > 0, "{s:?}");
        a.get_mut(&12).unwrap().ending = true;
        assert!(!scores(&a).iter().any(|x| x.0 == 12));
        // However many: never past what the kernel takes.
        let many = apps(&(1..100).map(|i| (i, Some(i as u64))).collect::<Vec<_>>());
        assert!(scores(&many).iter().all(|x| x.1 <= 1000));
    }

    #[test]
    fn only_as_many_are_ended_as_memory_needs() {
        let a = apps(&[(10, None), (11, Some(7)), (12, Some(3)), (13, Some(9))]);
        assert!(to_end(&a, 200, 1000, |_| 60).is_empty(), "enough free");
        assert_eq!(to_end(&a, 50, 1000, |_| 60), [3]);
        assert_eq!(to_end(&a, 50, 1000, |_| 30), [3, 7]);
        assert_eq!(to_end(&a, 0, 1000, |_| 0), [3, 7, 9], "all the frozen, never the one that runs");
        assert_eq!(to_end(&a, u64::MAX, 0, |_| u64::MAX), Vec::<u64>::new());
    }

    #[test]
    fn proc_texts_are_read_and_broken_ones_are_nothing() {
        let t = "MemTotal:        3958784 kB\nMemFree:  12 kB\nMemAvailable:    3775488 kB\n";
        assert_eq!(memory(t), Some((3_775_488, 3_958_784)));
        for bad in ["", "MemTotal: 5 kB", "MemAvailable: x kB\nMemTotal: 5 kB", "MemAvailable:\nMemTotal:"] {
            assert_eq!(memory(bad), None, "{bad:?}");
        }
    }
}
