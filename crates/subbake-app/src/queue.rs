//! Durable queue, with at most one in-flight job. Starting a queue is always explicit.
use crate::workspace::EpisodeId;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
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
}
impl QueueSnapshot {
    pub fn add(&mut self, id: JobId) {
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
