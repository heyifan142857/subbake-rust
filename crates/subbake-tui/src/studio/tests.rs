use super::*;
use ratatui::backend::TestBackend;
use std::{fs, time::Instant};
use subbake_app::{configuration::ConfigFile, queue::JobState};

const CUE: &str = "1\n00:00:01,000 --> 00:00:03,000\nHello!\n";

fn fixture() -> (Studio, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("fixture");
    let file = ConfigFile::parse("version = 4\n[tui]\ntheme='mono'").expect("config");
    let mut c = Configuration::new(dir.path().join("config.toml"), file);
    c.overrides.storage.runtime_dir = Some(dir.path().join(".runtime"));
    (
        Studio {
            config: Some(c),
            ..Default::default()
        },
        dir,
    )
}
fn drain(s: &mut Studio) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        s.poll();
        s.pump();
        if !s.busy() {
            break;
        }
        assert!(Instant::now() < deadline, "worker timeout");
        std::thread::sleep(Duration::from_millis(5))
    }
}
#[test]
fn mock_translation_requires_confirmation_on_repeat() {
    let (mut s, dir) = fixture();
    let path = dir.path().join("test.srt");
    fs::write(&path, CUE).expect("fixture");
    s.open(path.clone());
    drain(&mut s);
    s.reader_key(K::F(5));
    drain(&mut s);
    let out = s
        .reader
        .current()
        .and_then(|t| t.doc.output_path())
        .unwrap_or_else(|| panic!("{}", s.status))
        .to_owned();
    let first = fs::read_to_string(&out).expect("translated");
    assert!(first.contains("MOCK"));
    s.reader_key(K::F(5));
    drain(&mut s);
    assert_eq!(s.prompt, Some("Type OVERWRITE"));
    s.key(KeyEvent::new(K::Esc, M::NONE));
    assert_eq!(fs::read_to_string(&out).expect("published"), first);
    assert_eq!(fs::read_to_string(path).expect("original"), CUE);
}
#[test]
fn queued_series_runs_only_after_request_and_reopens_paused() {
    let (mut s, dir) = fixture();
    for i in 1..=2 {
        fs::write(dir.path().join(format!("S01E0{i}.srt")), CUE).expect("episode")
    }
    s.open(dir.path().into());
    drain(&mut s);
    assert!(!dir.path().join("SubBake Output").exists());
    s.queue_key(K::Char('a'));
    drain(&mut s);
    let w = s.queue.series.as_ref().expect("series");
    assert_eq!(w.snapshot.episodes.len(), 2);
    assert!(
        w.snapshot
            .episodes
            .iter()
            .all(|e| e.state == JobState::Completed),
        "{:?}",
        w.snapshot
            .episodes
            .iter()
            .map(|e| &e.state)
            .collect::<Vec<_>>()
    );
    drop(s);
    let w =
        subbake_app::workspace::Workspace::open(dir.path(), &Default::default()).expect("reopen");
    assert!(!w.snapshot.queue.enabled);
    assert!(w.snapshot.queue.pending.is_empty());
}
#[test]
fn tiny_and_wide_views_handle_composed_text() {
    let (mut s, _dir) = fixture();
    for (w, h) in [(1, 1), (40, 10), (120, 30)] {
        let mut t = Terminal::new(TestBackend::new(w, h)).expect("terminal");
        for key in [K::F(3), K::F(3), K::F(4), K::Char('i')] {
            s.key(KeyEvent::new(key, M::NONE));
            s.input.paste("hello\n字幕👩‍🍳");
            t.draw(|f| s.draw(f)).expect("render");
        }
        s.prompt = None;
        s.chat.visible = false;
    }
}

#[test]
fn navigation_tracks_visible_panel_and_keeps_help_and_quit_on_small_terminals() {
    let mut s = Studio::default();
    for width in 25..=130 {
        let header = s.header(width);
        assert!(header.len() <= usize::from(width));
        assert!(
            header.contains("q Quit") && header.contains("? Help"),
            "{width} {header}"
        );
    }
    s.key(KeyEvent::new(K::F(3), M::NONE));
    assert!(s.hints(60).contains(": Command"));
    s.key(KeyEvent::new(K::F(4), M::NONE));
    assert!(s.chat.visible && !s.options.show);
    assert!(s.hints(60).contains("Compose"));
    s.key(KeyEvent::new(K::F(1), M::NONE));
    assert!(s.help);
}
