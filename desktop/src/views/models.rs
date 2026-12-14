use super::*;
use subbake_app::{
    models::{ModelAction, ModelInstallState},
    workspace::SpeechOptions,
};
#[derive(Default)]
pub(super) struct Local {
    pub items: Vec<ModelInstallState>,
    pub speech: SpeechOptions,
    pub page: bool,
    remove: Option<String>,
}
pub(super) fn is_media(path: &std::path::Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "mkv"
                | "mp4"
                | "mov"
                | "webm"
                | "avi"
                | "m4v"
                | "mp3"
                | "wav"
                | "ogg"
                | "flac"
                | "m4a"
                | "aac"
        )
    })
}
impl Workspace {
    fn choose_models(&mut self, external: bool, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        self.picking = true;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select Qwen model folder".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = picker.await;
            let _ = this.update(cx, |v, cx| {
                v.picking = false;
                match result {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(path) = paths.pop() {
                            v.run(Command::Directory(Some(path), external), cx)
                        }
                    }
                    Ok(Ok(None)) => (),
                    _ => v.session.error = Some("Could not open folder picker".into()),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn local_models(&self, cx: &Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let idle = self.idle();
        let opts = &self.local.speech;
        let mut body=column().id("models").flex_1().p_6().overflow_y_scroll().gap_4()
 .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child("Local Models"))
 .child("Speech recognition")
 .child(div().text_color(t.muted).child("Installation requires uv and downloads an isolated CPU runtime. Configure SUBBAKE_ASR_PYTHON for CUDA."));
        body=body.child(row().gap_2()
            .child(button(t,"directory","Change directory",idle).on_click(cx.listener(|v,_,_,cx|v.choose_models(false,cx))))
            .child(button(t,"external","Link read-only",idle).on_click(cx.listener(|v,_,_,cx|v.choose_models(true,cx))))
            .child(button(t,"reset-models","Reset directory",idle).on_click(cx.listener(|v,_,_,cx|v.run(Command::Directory(None,false),cx)))))
            .child(div().text_xs().text_color(t.muted).child("Link verifies official snapshots in the selected folder. Reset unlinks them without deleting files."));
        for (i, m) in self.local.items.iter().enumerate() {
            let name = m.name.clone();
            let mut r = row()
                .gap_2()
                .flex_none()
                .bg(t.panel)
                .rounded(px(t.radius * 1.25))
                .p_3()
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(name.clone())
                        .child(div().text_xs().text_color(t.muted).child(format!(
                            "{} · {:.2} GB",
                            if m.installed {
                                "Installed"
                            } else {
                                "Not installed"
                            },
                            m.bytes as f64 / 1e9
                        )))
                        .child(
                            div()
                                .text_xs()
                                .truncate()
                                .child(m.path.display().to_string()),
                        ),
                );
            if m.installed && name.starts_with("qwen3-asr") {
                let selected = opts.model.as_deref().unwrap_or("qwen3-asr-0.6b") == name;
                let model = name.clone();
                r = r.child(
                    button(
                        t,
                        ("select", i),
                        if selected { "Selected" } else { "Use" },
                        idle,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.idle() {
                            v.local.speech.model = Some(model.clone());
                            v.store_options();
                            cx.notify()
                        }
                    })),
                );
            }
            if m.managed {
                let id = name.clone();
                let confirm = self.local.remove.as_ref() == Some(&name);
                r = r.child(
                    button(
                        t,
                        ("remove", i),
                        if confirm { "Confirm removal" } else { "Remove" },
                        idle,
                    )
                    .text_color(t.danger)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if !v.idle() {
                            return;
                        }
                        if confirm {
                            v.local.remove = None;
                            v.run(Command::Models(ModelAction::Uninstall, id.clone()), cx);
                        } else {
                            v.local.remove = Some(id.clone());
                            cx.notify()
                        }
                    })),
                );
            }
            let action = if m.installed {
                ModelAction::Verify
            } else {
                ModelAction::Install
            };
            body =
                body.child(r.child(
                    button(t, ("install", i), format!("{action:?}"), idle).on_click(cx.listener(
                        move |v, _, _, cx| v.run(Command::Models(action, name.clone()), cx),
                    )),
                ));
        }
        let mut devices = row().gap_2().child("Device");
        for d in ["auto", "cpu", "cuda"] {
            devices = devices.child(
                button(t, d, d.to_uppercase(), idle)
                    .when(opts.device.as_deref().unwrap_or("auto") == d, |b| {
                        b.bg(t.tint).text_color(t.accent)
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.idle() {
                            v.local.speech.device = Some(d.into());
                            v.store_options();
                            cx.notify()
                        }
                    })),
            );
        }
        body.child(devices)
            .child(
                button(
                    t,
                    "coarse",
                    if opts.approximate {
                        "Approximate timing"
                    } else {
                        "Align when available"
                    },
                    idle,
                )
                .self_start()
                .on_click(cx.listener(|v, _, _, cx| {
                    if v.idle() {
                        v.local.speech.approximate = !v.local.speech.approximate;
                        v.store_options();
                        cx.notify()
                    }
                })),
            )
            .child(
                div().text_color(t.muted).child(
                    "Translation · Hy-MT2 is unavailable pending dialogue quality validation.",
                ),
            )
    }
}
