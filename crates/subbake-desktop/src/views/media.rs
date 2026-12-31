use super::*;
use crate::{state::Document, tasks::MediaInput};
use std::path::Path;
use subbake_app::workspace::EpisodeSource;

pub(super) struct Prompt {
    pub input: MediaInput,
    pub tracks: Option<Vec<EpisodeSource>>,
}

impl Workspace {
    pub(super) fn ask_media(&mut self, input: MediaInput, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        self.app_menu = None;
        self.media = Some(Prompt {
            input,
            tracks: None,
        });
        cx.notify()
    }

    pub(super) fn select_episode(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(s) = &mut self.series else { return };
        let Some(ep) = s.snapshot.episodes.iter().find(|ep| ep.id == id) else {
            return;
        };
        if ep.source.is_none() {
            if let [EpisodeSource::Media(path)] = ep.choices.as_slice() {
                let path = path.clone();
                self.ask_episode_media(id, &path, cx);
            } else {
                self.show_files(cx);
                self.session.message = Some(format!("Choose a source for {id} in Files."));
            }
            return;
        }
        s.snapshot.current = Some(id.into());
        self.load_episode(false, cx)
    }
    pub(super) fn ask_episode_media(&mut self, id: &str, path: &Path, cx: &mut Context<Self>) {
        let Some(s) = &self.series else { return };
        let Some(ep) = s.snapshot.episodes.iter().find(|ep| ep.id == id) else {
            return;
        };
        if s.snapshot.queue.pending.contains(&ep.id) {
            return;
        }
        let output = ep.transcript_path(&s.root);
        self.ask_media(
            MediaInput {
                path: s.root.join(path),
                episode: Some((ep.id.clone(), output)),
            },
            cx,
        );
    }

    fn import_media(&mut self, track: EpisodeSource, cx: &mut Context<Self>) {
        let Some(p) = self.media.take() else { return };
        let mut settings = subbake_app::transcription::TranscriptionSettings::default();
        if let Some(Ok(c)) = self.session.config.as_ref().map(|c| c.settings()) {
            subbake_app::transcription::apply_asr_configuration(&mut settings, &c)
        }
        self.local.speech.apply(&mut settings);
        self.run(Command::Media(p.input, track, Box::new(settings)), cx)
    }
    pub(super) fn imported(
        &mut self,
        doc: Box<Document>,
        coarse: bool,
        input: MediaInput,
        track: EpisodeSource,
        cx: &mut Context<Self>,
    ) {
        let message = match track {
            EpisodeSource::Text(..) => "Subtitles extracted",
            _ if coarse => "Transcript saved · Approximate timing",
            _ => "Transcript saved · Aligned",
        };
        if let Some((id, output)) = input.episode {
            let Some(s) = &mut self.series else { return };
            let Some(ep) = s.snapshot.episodes.iter_mut().find(|e| e.id == id) else {
                return;
            };
            let Ok(path) = input.path.strip_prefix(&s.root) else {
                return;
            };
            ep.source = Some(match track {
                EpisodeSource::Text(_, i) => EpisodeSource::Text(path.into(), i),
                EpisodeSource::Audio(_, i) => EpisodeSource::Audio(path.into(), i),
                _ => return,
            });
            ep.original = output.strip_prefix(&s.root).ok().map(PathBuf::from);
            ep.approximate = coarse;
            s.snapshot.current = Some(id);
            {
                self.preview_id += 1;
                self.open_tab(doc.input.document.path.clone(), cx);
                self.session.document = Some(*doc);
                self.find = None;
                self.selected = None;
                self.scroll = UniformListScrollHandle::new();
                self.issues = false;
            }
            self.persist()
        } else {
            self.finish(Outcome::Opened(doc), false, cx);
        }
        self.session.message = Some(message.into());
    }

    pub(super) fn media_dialog(&self, p: &Prompt, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let name = p
            .input
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut panel =
            column()
                .w(px(460.))
                .max_w_full()
                .gap_3()
                .p_5()
                .rounded_lg()
                .bg(t.popover)
                .text_color(t.text)
                .border_1()
                .border_color(t.line)
                .shadow_lg()
                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(
                    if p.tracks.is_some() {
                        "Choose a track"
                    } else {
                        "Extract subtitles?"
                    },
                ))
                .child(div().truncate().text_color(t.accent).child(name));
        let mut actions =
            row()
                .gap_2()
                .justify_end()
                .child(
                    button(t, "cancel-media", "Cancel", true).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.media = None;
                            cx.notify()
                        },
                    )),
                );
        if let Some(tracks) = &p.tracks {
            if tracks.is_empty() {
                panel = panel.child("No supported text subtitle or audio tracks found.");
            } else {
                let dest = p
                    .input
                    .episode
                    .as_ref()
                    .map(|(_, out)| out.clone())
                    .unwrap_or_else(|| p.input.path.with_extension("source.srt"));
                panel = panel.child(
                    div()
                        .text_xs()
                        .text_color(t.muted)
                        .child(format!("Save to {}", dest.display())),
                );
                let mut list = column()
                    .id("tracks")
                    .max_h(px(200.))
                    .overflow_y_scroll()
                    .gap_1();
                for (i, track) in tracks.iter().enumerate() {
                    let label = match track {
                        EpisodeSource::Text(_, n) => {
                            format!("Extract embedded subtitles · Track {n}")
                        }
                        EpisodeSource::Audio(_, n) => {
                            format!("Transcribe audio locally · Track {n}")
                        }
                        _ => continue,
                    };
                    let track = track.clone();
                    list = list.child(
                        button(t, ("media-track", i), label, true)
                            .justify_start()
                            .on_click(
                                cx.listener(move |v, _, _, cx| v.import_media(track.clone(), cx)),
                            ),
                    );
                }
                panel = panel.child(list)
            }
        } else {
            panel=panel.child(div().text_color(t.muted).child("Check for embedded subtitles and audio first. Nothing will be extracted or transcribed until you choose a track."));
            actions = actions.child(primary(t, "inspect-media", "Check tracks", true).on_click(
                cx.listener(|v, _, _, cx| {
                    if let Some(p) = v.media.take() {
                        v.run(Command::Probe(p.input), cx)
                    }
                }),
            ));
        }
        let panel = panel.child(actions);
        let panel = if self.prefs.motion {
            panel
                .with_animation(
                    "media-dialog-enter",
                    Animation::new(Duration::from_millis(
                        (140.0 * self.prefs.pace_factor()).round() as u64,
                    ))
                    .with_easing(ease_out_quint()),
                    |d, delta| d.opacity(delta),
                )
                .into_any_element()
        } else {
            panel.into_any_element()
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x09070699))
            .p_4()
            .child(panel)
    }
}
