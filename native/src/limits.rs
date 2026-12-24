//! What a provider said about when one account may read again.

use crate::live::intern_name;
use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime},
};

const SHORTEST: Duration = Duration::from_secs(30);
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// GitHub makes an account wait that reads more than 900 times a minute.
const MOST_READS: usize = 850;
const COUNTED_FOR: Duration = Duration::from_secs(60);
/// When to look again if every counted read is still under way.
const SOON: Duration = Duration::from_secs(1);

struct Pause {
    since: SystemTime,
    lasts: Duration,
}

/// Reads that are asked for together.
struct Batch {
    id: u64,
    count: usize,
    ended: Option<Instant>,
}

#[derive(Default)]
struct State {
    batches: Vec<Batch>,
    last_batch: u64,
    pause: Option<Pause>,
    failures: u32,
    signed_out: bool,
}

impl State {
    fn until(&mut self, now: SystemTime) -> Option<SystemTime> {
        let pause = self.pause.as_mut()?;
        // After the computer's clock was moved back, nobody can tell how much of the pause is over.
        // Starting it again keeps it from lasting longer than the provider asked for.
        pause.since = pause.since.min(now);
        pause
            .since
            .checked_add(pause.lasts)
            .filter(|until| *until > now)
    }
}

/// Shared by every copy of one connected account. Connecting again starts a new one.
#[derive(Clone, Default)]
pub struct Limit(Arc<Mutex<State>>);

impl Limit {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }
    /// When the provider allows the next request, while that is still ahead.
    pub fn until(&self, now: SystemTime) -> Option<SystemTime> {
        self.state().until(now)
    }
    /// The provider refused a request at `now` and asked for a pause of `wait`. If it didn't say how
    /// long, the pause doubles with each refusal.
    pub fn refused(&self, now: SystemTime, wait: Option<Duration>) {
        let mut state = self.state();
        let current = state.until(now);
        if current.is_none() {
            state.failures += 1;
        }
        let doubled = SHORTEST * 2_u32.pow((state.failures - 1).min(5));
        let lasts = wait
            .filter(|wait| now.checked_add(*wait).is_some())
            .unwrap_or(doubled.min(LONGEST));
        if current.is_none_or(|until| until < now + lasts) {
            state.pause = Some(Pause { since: now, lasts });
        }
    }
    /// A request sent at `sent` was answered.
    pub fn answered(&self, sent: SystemTime) {
        let mut state = self.state();
        state.signed_out = false;
        // An answer to a request from before the pause says nothing about the pause.
        let over = |pause: &Pause| sent.duration_since(pause.since).is_ok_and(|t| t >= pause.lasts);
        if state.pause.as_ref().is_none_or(over) {
            state.pause = None;
            state.failures = 0;
        }
    }
    /// Counts `count` more reads by this account, or says how long to wait before asking again.
    pub fn reads(&self, count: usize, now: Instant) -> Result<Reads, Duration> {
        let mut state = self.state();
        let age = |ended: Instant| now.saturating_duration_since(ended);
        state.batches.retain(|batch| batch.ended.is_none_or(|ended| age(ended) < COUNTED_FOR));
        let counted: usize = state.batches.iter().map(|batch| batch.count).sum();
        if counted > 0 && counted + count > MOST_READS {
            let first = state.batches.iter().filter_map(|batch| batch.ended).min();
            return Err(first.map_or(SOON, |ended| COUNTED_FOR - age(ended)));
        }
        state.last_batch += 1;
        let id = state.last_batch;
        state.batches.push(Batch { id, count, ended: None });
        Ok(Reads { limit: self.clone(), id })
    }
    pub fn sign_in_expired(&self) {
        self.state().signed_out = true;
    }
    pub fn signed_out(&self) -> bool {
        self.state().signed_out
    }
}

/// Reads that are under way. They count until a minute after this is dropped.
pub struct Reads {
    limit: Limit,
    id: u64,
}

impl Drop for Reads {
    fn drop(&mut self) {
        let mut state = self.limit.state();
        if let Some(batch) = state.batches.iter_mut().find(|batch| batch.id == self.id) {
            batch.ended = Some(Instant::now());
        }
    }
}

/// How long until `then`, rounded up so that waiting that long is enough.
pub fn wait(now: SystemTime, then: SystemTime) -> String {
    let left = then.duration_since(now).unwrap_or_default();
    match left.as_millis().div_ceil(1000) as u64 {
        0..60 => "less than a minute".into(),
        seconds => plural(seconds.div_ceil(60), "minute"),
    }
}

/// How long ago `then` was.
pub fn age(now: SystemTime, then: SystemTime) -> String {
    let Ok(age) = now.duration_since(then) else {
        // The computer's clock was moved back.
        return "at an unknown time".into();
    };
    let minutes = age.as_secs() / 60;
    match minutes {
        0 => "just now".into(),
        1..60 => format!("{} ago", plural(minutes, "minute")),
        60..1440 => format!("{} ago", plural(minutes / 60, "hour")),
        _ => format!("{} ago", plural(minutes / 1440, "day")),
    }
}

pub fn plural(count: u64, unit: &str) -> String {
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

pub fn wait_message(provider: &str, now: SystemTime, until: SystemTime) -> &'static str {
    intern_name(&format!(
        "{provider} asked Canopy to slow down. Try again in {}.",
        wait(now, until)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + seconds)
    }

    #[test]
    fn the_provider_decides_how_long_a_pause_lasts() {
        let limit = Limit::default();
        assert_eq!(limit.until(at(0)), None);
        limit.refused(at(0), Some(Duration::from_secs(90)));
        assert_eq!(limit.until(at(0)), Some(at(90)));
        assert_eq!(limit.until(at(89)), Some(at(90)));
        assert_eq!(limit.until(at(90)), None);
        // A shorter answer to an earlier request doesn't cut the pause short.
        limit.refused(at(1), Some(Duration::from_secs(4)));
        assert_eq!(limit.until(at(1)), Some(at(90)));
    }

    #[test]
    fn a_pause_without_a_usable_time_doubles_up_to_fifteen_minutes() {
        let limit = Limit::default();
        let mut now = 0;
        for seconds in [30, 60, 120, 240, 480, 900, 900] {
            limit.refused(at(now), (now > 0).then_some(Duration::MAX));
            // Another request that was already on its way counts once.
            limit.refused(at(now), None);
            assert_eq!(limit.until(at(now)), Some(at(now + seconds)));
            now += seconds;
        }
        limit.answered(at(now - 1));
        limit.refused(at(now), None);
        assert_eq!(limit.until(at(now)), Some(at(now + 900)));
        now += 900;
        limit.answered(at(now));
        limit.refused(at(now), None);
        assert_eq!(limit.until(at(now)), Some(at(now + 30)));
    }

    #[test]
    fn a_changed_clock_never_makes_a_pause_longer() {
        let day = 24 * 3600;
        let pause = || {
            let limit = Limit::default();
            limit.refused(at(day), Some(Duration::from_secs(90)));
            limit
        };
        let back = pause();
        assert_eq!(back.until(at(0)), Some(at(90)));
        assert_eq!(back.until(at(89)), Some(at(90)));
        assert_eq!(back.until(at(90)), None);
        // Set to the right time again before the pause was over.
        let twice = pause();
        assert_eq!(twice.until(at(0)), Some(at(90)));
        assert_eq!(twice.until(at(day)), None);
        assert_eq!(pause().until(at(2 * day)), None);
        // An answer that was on its way since before the pause leaves it as it is.
        let limit = pause();
        limit.answered(at(day - 60));
        assert_eq!(limit.until(at(day)), Some(at(day + 90)));
    }

    #[test]
    fn copies_share_a_limit_and_other_accounts_do_not() {
        let (limit, other) = (Limit::default(), Limit::default());
        limit.clone().refused(at(0), None);
        limit.clone().sign_in_expired();
        assert!(limit.until(at(0)).is_some() && limit.signed_out());
        assert!(other.until(at(0)).is_none() && !other.signed_out());
        limit.answered(at(1));
        assert!(!limit.signed_out());
    }

    #[test]
    fn reads_count_for_everyone_until_a_minute_after_they_end() {
        let (limit, other) = (Limit::default(), Limit::default());
        let begun = Instant::now();
        let after = |seconds| begun + Duration::from_secs(seconds);
        let open = limit.reads(800, begun).ok().unwrap();
        let copy = limit.clone();
        assert!(copy.reads(50, begun).is_ok());
        assert!(other.reads(850, begun).is_ok());
        // One that is still under way counts, however long it takes.
        assert_eq!(limit.reads(51, after(120)).err(), Some(SOON));
        drop(open);
        let ended = Instant::now();
        let left = copy.reads(51, ended).err().unwrap();
        assert!(left > Duration::from_secs(50) && left <= COUNTED_FOR, "{left:?}");
        assert!(copy.reads(51, ended + left).is_ok());
        // More than all that is allowed still gets its turn.
        assert!(Limit::default().reads(MOST_READS + 1, begun).is_ok());
    }

    #[test]
    fn times_read_naturally() {
        let text = |seconds| wait(at(0), at(seconds));
        assert_eq!(text(0), "less than a minute");
        assert_eq!(text(60), "1 minute");
        assert_eq!(text(61), "2 minutes");
        let text = |tenths: u64| wait(at(0), at(0) + Duration::from_millis(tenths * 100));
        assert_eq!(text(589), "less than a minute");
        assert_eq!(text(599), "1 minute");
        assert_eq!(text(609), "2 minutes");
        let text = |seconds| age(at(seconds), at(0));
        assert_eq!(text(59), "just now");
        assert_eq!(text(60), "1 minute ago");
        assert_eq!(text(7200), "2 hours ago");
        assert_eq!(text(86400), "1 day ago");
        assert_eq!(age(at(0), at(1)), "at an unknown time");
    }
}
