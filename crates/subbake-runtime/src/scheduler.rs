//! Queue transitions shared by interactive clients. Only one episode owns the writer.
use crate::{
    state::Configuration,
    tasks::{Active, Command},
};
use std::collections::BTreeSet;
use subbake_app::{
    AppError, AppResult,
    queue::JobState,
    workspace::{JobRequest, JobResult, SpeechOptions, Workspace},
};

#[derive(Clone, Copy)]
pub enum Scope<'a> {
    Current,
    Selected(&'a BTreeSet<String>),
    Season,
    Retry,
    All,
}
pub fn enqueue(s: &mut Workspace, scope: Scope<'_>) {
    let a = &mut s.snapshot;
    let season = a
        .episodes
        .iter()
        .find(|e| Some(&e.id) == a.current.as_ref())
        .map(|e| e.season);
    for ep in &mut a.episodes {
        let include = match scope {
            Scope::Current => Some(&ep.id) == a.current.as_ref(),
            Scope::Season => Some(ep.season) == season && season.is_some(),
            Scope::Selected(ids) => ids.contains(&ep.id),
            Scope::Retry => matches!(ep.state, JobState::Failed(_)),
            Scope::All => true,
        };
        if include
            && ep.source.is_some()
            && !matches!(ep.state, JobState::Running | JobState::Completed)
        {
            ep.state = JobState::Pending;
            a.queue.add(ep.id.clone());
        }
    }
    a.queue.enabled = true;
}
pub fn next(
    s: &mut Workspace,
    config: Option<&Configuration>,
    speech: &SpeechOptions,
) -> AppResult<Option<Command>> {
    let a = &mut s.snapshot;
    if !a.queue.enabled || a.queue.running.is_some() {
        return Ok(None);
    }
    let Some(Ok(settings)) = config.map(Configuration::settings) else {
        a.queue.enabled = false;
        return Err(AppError::invalid_input(
            "Check your profile before starting the queue",
        ));
    };
    let Some(id) = a.queue.start_next() else {
        return Ok(None);
    };
    let Some(ep) = a.episodes.iter_mut().find(|e| e.id == id) else {
        a.queue.recover();
        return Err(AppError::invalid_input("Episode is missing"));
    };
    ep.state = JobState::Running;
    let job = JobRequest {
        auto_sync: s.settings.auto_sync,
        speech: speech.clone(),
        root: s.root.clone(),
        episode: ep.clone(),
        settings,
    };
    if let Err(err) = s.save() {
        finish(s, None, true);
        return Err(err);
    }
    Ok(Some(Command::Episode(Box::new(job))))
}
pub fn record(s: &mut Workspace, job: &JobResult) -> AppResult<u32> {
    let a = &mut s.snapshot;
    let ep = a
        .episodes
        .iter_mut()
        .find(|e| Some(&e.id) == a.queue.running.as_ref())
        .ok_or_else(|| AppError::invalid_input("No running episode"))?;
    let out = job
        .translation
        .outcome
        .output_path
        .as_ref()
        .ok_or_else(|| AppError::invalid_input("No output written"))?;
    ep.output = out.strip_prefix(&s.root).ok().map(Into::into);
    ep.original = job.original.strip_prefix(&s.root).ok().map(Into::into);
    ep.approximate = job.approximate;
    ep.state = JobState::Completed;
    Ok(ep.revision)
}
pub fn finish(s: &mut Workspace, error: Option<String>, closing: bool) {
    if closing {
        s.snapshot.queue.enabled = false;
    }
    let a = &mut s.snapshot;
    if let Some(id) = a.queue.running.take()
        && let Some(e) = a.episodes.iter_mut().find(|e| e.id == id)
        && e.state == JobState::Running
    {
        if closing {
            e.state = JobState::Pending;
            a.queue.pending.push_front(id);
        } else {
            e.state = error.map_or(JobState::Cancelled, JobState::Failed);
        }
    }
}
pub fn cancel(s: &mut Workspace, active: Option<&mut Active>) {
    let a = &mut s.snapshot;
    a.queue.enabled = false;
    for e in &mut a.episodes {
        if a.queue.pending.contains(&e.id) {
            e.state = JobState::Cancelled;
        }
    }
    a.queue.pending.clear();
    if a.queue.running.is_some()
        && let Some(job) = active
    {
        job.cancel();
    }
}

#[test]
fn selected_work_is_exclusive_and_recovers_on_exit() {
    let root = tempfile::tempdir().expect("temp");
    for i in 1..=3 {
        std::fs::write(root.path().join(format!("S01E0{i}.srt")), "").expect("write");
    }
    let mut s = Workspace::open(root.path(), &Default::default()).expect("scan");
    let config = Configuration::new(
        root.path().join("config.toml"),
        subbake_app::configuration::ConfigFile::parse("version = 4").expect("configuration"),
    );
    let ids = BTreeSet::from(["S01E01".into(), "S01E03".into()]);
    enqueue(&mut s, Scope::Selected(&ids));
    assert!(
        next(&mut s, Some(&config), &Default::default())
            .expect("next")
            .is_some()
    );
    assert!(
        next(&mut s, Some(&config), &Default::default())
            .expect("busy")
            .is_none()
    );
    finish(&mut s, None, true);
    assert_eq!(s.snapshot.queue.pending, ["S01E01", "S01E03"]);
    assert!(!s.snapshot.queue.enabled);
    cancel(&mut s, None);
    assert_eq!(s.snapshot.episodes[1].state, JobState::Pending);
    assert_eq!(s.snapshot.episodes[2].state, JobState::Cancelled);
}
