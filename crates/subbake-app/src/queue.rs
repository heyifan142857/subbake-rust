//! Durable queue, with at most one in-flight job. Starting a queue is always explicit.
use crate::workspace::EpisodeId;
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, time::Duration};
pub type JobId = EpisodeId;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum JobState {
    #[default]
    Pending,
    Running,
    Completed,
    Cancelled,
    Failed(String),
}
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct QueueSnapshot {
    pub pending: VecDeque<JobId>,
    pub running: Option<JobId>,
    #[serde(skip)]
    pub enabled: bool,
    #[serde(skip)]
    pub timing: QueueTiming,
}
impl QueueSnapshot {
    pub fn add(&mut self, id: JobId) {
        if self.running.is_none() && self.pending.is_empty() {
            self.timing = QueueTiming::default();
        }
        if !self.pending.contains(&id) && self.running.as_ref() != Some(&id) {
            self.pending.push_back(id);
        }
    }
    pub fn prioritize(&mut self, id: &str) {
        if let Some(i) = self.pending.iter().position(|x| x == id)
            && let Some(item) = self.pending.remove(i)
        {
            self.pending.push_front(item);
        }
    }
    pub fn start_next(&mut self) -> Option<JobId> {
        if !self.enabled || self.running.is_some() {
            return None;
        }
        self.running = self.pending.pop_front();
        self.enabled = self.running.is_some();
        self.running.clone()
    }
    pub fn recover(&mut self) {
        self.enabled = false;
        if let Some(id) = self.running.take() {
            self.pending.retain(|x| x != &id);
            self.pending.push_front(id)
        }
    }
}

impl QueueSnapshot {
    pub fn move_to(&mut self, id: &str, target: &str) {
        let index = |key: &str| self.pending.iter().position(|x| x == key);
        if let (Some(from), Some(to)) = (index(id), index(target))
            && let Some(item) = self.pending.remove(from)
        {
            self.pending.insert(to, item);
        }
    }
}
#[test]
fn reorder_pending_in_either_direction() {
    let mut q = QueueSnapshot::default();
    for id in ["a", "b", "c"] {
        q.add(id.into());
    }
    q.move_to("a", "c");
    assert_eq!(q.pending, ["b", "c", "a"]);
    q.move_to("a", "b");
    assert_eq!(q.pending, ["a", "b", "c"]);
    q.move_to("b", "missing");
    assert_eq!(q.pending, ["a", "b", "c"]);
}

/// Estimates processing time, excluding pauses and previous queue runs.
#[derive(Default, Debug, Clone)]
pub struct QueueTiming {
    elapsed: Duration,
    completed: u32,
    projection: Option<Duration>,
}
impl QueueTiming {
    pub fn complete(&mut self, elapsed: Duration) {
        self.elapsed += elapsed;
        self.completed += 1;
    }
    pub fn project(&mut self, elapsed: Duration, left: Duration) {
        self.projection = Some(elapsed.saturating_add(left));
    }
    pub fn remaining(
        &self,
        pending: usize,
        current: Option<(Duration, Option<Duration>)>,
    ) -> Option<Duration> {
        let typical = self
            .elapsed
            .checked_div(self.completed)
            .or_else(|| current.and_then(|(elapsed, left)| left.map(|d| elapsed.saturating_add(d))))
            .or(self.projection);
        let active = match current {
            Some((_, Some(left))) => left,
            Some((elapsed, None)) => typical?.checked_sub(elapsed).filter(|d| !d.is_zero())?,
            None => Duration::ZERO,
        };
        if pending == 0 {
            return Some(active);
        }
        active.checked_add(typical?.checked_mul(u32::try_from(pending).ok()?)?)
    }
}
#[test]
fn queue_time_uses_only_scheduled_work_and_excludes_pause() {
    let d = Duration::from_secs;
    let mut q = QueueSnapshot::default();
    q.add("one".into());
    assert_eq!(q.timing.remaining(2, None), None);
    assert_eq!(
        q.timing.remaining(2, Some((d(10), Some(d(20))))),
        Some(d(80))
    );
    q.timing.complete(d(36));
    q.timing.complete(d(44));
    assert_eq!(q.timing.remaining(2, None), Some(d(80)));
    assert_eq!(q.timing.remaining(2, Some((d(15), None))), Some(d(105)));
    assert_eq!(
        q.timing.remaining(2, Some((d(15), Some(d(10))))),
        Some(d(90))
    );
    q.pending.clear();
    q.add("next".into());
    assert_eq!(q.timing.remaining(1, None), None);
}
