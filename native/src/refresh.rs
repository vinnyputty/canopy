//! Decides which open root is read next, and when. It keeps Electron's timing.

use std::{
    collections::BTreeMap,
    time::{Duration, SystemTime},
};

pub const ACTIVE: Duration = Duration::from_secs(30);
const LONGEST: Duration = Duration::from_secs(60 * 60);

struct Root {
    active: bool,
    interval: Duration,
    due: SystemTime,
    /// When the provider last sent the whole tree.
    loaded: Option<SystemTime>,
}

impl Root {
    fn wait(&mut self, now: SystemTime) {
        self.due = now + self.interval;
        if !self.active {
            self.interval = (self.interval * 2).min(LONGEST);
        }
    }
    fn ready(&self) -> SystemTime {
        self.loaded
            .map_or(self.due, |loaded| self.due.max(loaded + ACTIVE))
    }
}

/// Roots are named by their issue key. Each has one entry however many places show it.
#[derive(Default)]
pub struct Schedule(BTreeMap<String, Root>);

fn name(root: &str) -> String {
    root.to_ascii_lowercase()
}

impl Schedule {
    /// Matches the open roots, each with when the provider last sent its tree. `active` is the one
    /// on screen while the app is in front. A root that opens or becomes active is due at once.
    pub fn sync<'a>(
        &mut self,
        open: impl IntoIterator<Item = (&'a str, Option<SystemTime>)>,
        active: Option<&str>,
        now: SystemTime,
    ) {
        let active = active.map(name);
        let open: BTreeMap<_, _> = open.into_iter().map(|(root, at)| (name(root), at)).collect();
        self.0.retain(|root, _| open.contains_key(root));
        for (root, loaded) in open {
            let active = active.as_ref() == Some(&root);
            let interval = if active { ACTIVE } else { ACTIVE * 2 };
            let entry = self.0.entry(root).or_insert(Root {
                active,
                interval,
                due: now,
                loaded,
            });
            if entry.active != active {
                entry.active = active;
                entry.interval = interval;
                if active {
                    entry.due = now;
                } else {
                    entry.wait(now);
                }
            }
            // The computer's clock was moved back.
            if entry.due > now + entry.interval || entry.loaded.is_some_and(|at| at > now) {
                entry.due = now;
                entry.loaded = None;
            }
        }
    }

    /// The root to read now. The active one goes first, then the one that has waited longest.
    pub fn next(&self, now: SystemTime) -> Option<String> {
        self.0
            .iter()
            .filter(|(_, root)| root.ready() <= now)
            .min_by_key(|(_, root)| (!root.active, root.due))
            .map(|(name, _)| name.clone())
    }

    /// Reads the active root as soon as it may be read, for example after the network came back.
    pub fn hurry(&mut self, now: SystemTime) {
        for root in self.0.values_mut().filter(|root| root.active) {
            root.due = now;
        }
    }

    /// Reads `root` again as soon as possible, because the last answer could not be used.
    pub fn again(&mut self, root: &str, now: SystemTime) {
        if let Some(root) = self.0.get_mut(&name(root)) {
            root.due = now;
            root.loaded = None;
        }
    }

    /// A read ended at `now`, with the whole tree if `loaded`.
    pub fn finish(&mut self, root: &str, now: SystemTime, loaded: bool) {
        if let Some(root) = self.0.get_mut(&name(root)) {
            root.wait(now);
            if loaded {
                root.loaded = Some(now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + seconds)
    }

    /// Reads everything due during `seconds`, once a second, and returns when.
    fn reads(schedule: &mut Schedule, seconds: std::ops::Range<u64>) -> Vec<(String, u64)> {
        let mut found = vec![];
        for second in seconds {
            while let Some(root) = schedule.next(at(second)) {
                schedule.finish(&root, at(second), true);
                found.push((root, second));
            }
        }
        found
    }

    fn times(found: &[(String, u64)], root: &str) -> Vec<u64> {
        found
            .iter()
            .filter(|(name, _)| name == root)
            .map(|(_, at)| *at)
            .collect()
    }

    #[test]
    fn the_active_root_is_read_every_thirty_seconds_and_others_ever_less_often() {
        let mut schedule = Schedule::default();
        schedule.sync([("B", None), ("A", None), ("a", None)], Some("A"), at(0));
        assert_eq!(schedule.next(at(0)).unwrap(), "a");
        let found = reads(&mut schedule, 0..4 * 3600);
        assert_eq!(times(&found, "a")[..4], [0, 30, 60, 90]);
        assert_eq!(times(&found, "a").len(), 4 * 120);
        assert_eq!(
            times(&found, "b"),
            [0, 60, 180, 420, 900, 1860, 3780, 7380, 10980]
        );
    }

    #[test]
    fn leaving_the_app_slows_every_root_and_coming_back_reads_the_active_one() {
        let mut schedule = Schedule::default();
        schedule.sync([("A", None), ("B", None)], Some("A"), at(0));
        reads(&mut schedule, 0..11);
        schedule.sync([("A", None), ("B", None)], None, at(11));
        assert_eq!(
            reads(&mut schedule, 11..600),
            [("b".into(), 60), ("a".into(), 71), ("b".into(), 180), ("a".into(), 191), ("b".into(), 420), ("a".into(), 431)]
        );
        schedule.sync([("A", None), ("B", None)], Some("A"), at(600));
        assert_eq!(reads(&mut schedule, 600..631), [("a".into(), 600), ("a".into(), 630)]);
        // Coming back right after a read waits out its thirty seconds.
        schedule.sync([("A", None), ("B", None)], None, at(631));
        schedule.sync([("A", None), ("B", None)], Some("A"), at(640));
        assert_eq!(reads(&mut schedule, 640..670), [("a".into(), 660)]);
    }

    #[test]
    fn a_failed_read_waits_like_any_other() {
        let mut schedule = Schedule::default();
        schedule.sync([("A", None)], Some("A"), at(0));
        schedule.finish("A", at(0), false);
        assert_eq!(schedule.next(at(29)), None);
        schedule.hurry(at(5));
        assert_eq!(schedule.next(at(5)).as_deref(), Some("a"));
        schedule.finish("A", at(5), true);
        schedule.hurry(at(6));
        assert_eq!(schedule.next(at(34)), None);
        assert_eq!(schedule.next(at(35)).as_deref(), Some("a"));
        schedule.finish("A", at(35), true);
        schedule.again("A", at(36));
        assert_eq!(schedule.next(at(36)).as_deref(), Some("a"));
    }

    #[test]
    fn a_root_that_was_just_loaded_is_not_read_again_at_once() {
        let mut schedule = Schedule::default();
        schedule.sync([("A", Some(at(0)))], Some("A"), at(1));
        assert_eq!(reads(&mut schedule, 1..61), [("a".into(), 30), ("a".into(), 60)]);
    }

    #[test]
    fn closed_roots_are_forgotten() {
        let mut schedule = Schedule::default();
        schedule.sync([("A", None), ("B", None)], Some("A"), at(0));
        schedule.sync([("B", None)], Some("B"), at(0));
        schedule.finish("A", at(0), true);
        assert_eq!(schedule.next(at(0)).as_deref(), Some("b"));
        schedule.sync([], None, at(0));
        assert_eq!(schedule.next(at(9999)), None);
    }

    #[test]
    fn a_clock_moved_back_does_not_stop_reads() {
        for worked in [true, false] {
            let mut schedule = Schedule::default();
            schedule.sync([("A", None)], Some("A"), at(500_000));
            schedule.finish("A", at(500_000), worked);
            for earlier in [499_990, 0] {
                schedule.sync([("A", None)], Some("A"), at(earlier));
                assert_eq!(schedule.next(at(earlier)).as_deref(), Some("a"));
                schedule.finish("A", at(earlier), worked);
            }
        }
    }
}
