use super::*;
use crate::components::input::Input;
use subbake_app::season_memory::SeasonMemory;
pub(super) struct EditorState {
    data: SeasonMemory,
    season: u32,
    tm: bool,
    key: Entity<Input>,
    value: Entity<Input>,
    selected: Option<String>,
    delete: bool,
    page: usize,
}
impl Workspace {
    pub(super) fn season_data(&mut self, tm: bool, save: bool, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        let Some(s) = &self.series else { return };
        let Some(ep) = s
            .snapshot
            .episodes
            .iter()
            .find(|e| Some(&e.id) == s.snapshot.current.as_ref())
        else {
            return;
        };
        let season = ep.season;
        let root = s.root.clone();
        let Some(Ok(settings)) = self.session.config.as_ref().map(|c| c.settings()) else {
            self.session.error = Some("Check your profile first".into());
            cx.notify();
            return;
        };
        let pending = if save {
            self.memory.as_ref().map(|e| e.data.clone())
        } else {
            None
        };
        let id = self.preview_id;
        self.picking = true;
        let task = cx.background_executor().spawn(async move {
            match pending {
                Some(d) => d.save(),
                None => SeasonMemory::open(root, season, &settings, tm),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |v, cx| {
                v.picking = false;
                if id != v.preview_id {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(data) => {
                        v.session.reset_status();
                        v.report = None;
                        v.memory = Some(EditorState {
                            season,
                            data,
                            tm,
                            key: Input::new(String::new(), cx),
                            value: Input::composer(cx),
                            selected: None,
                            delete: false,
                            page: 0,
                        });
                    }
                    Err(e) => v.session.error = Some(tasks::message(&e)),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn memory_panel(&self, e: &EditorState, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let tm = e.tm;
        let n = e.data.entries.len();
        let page = e.page.min(n.saturating_sub(1) / 30);
        let mut list = column()
            .id("memory-rows")
            .flex_1()
            .overflow_y_scroll()
            .min_h_0();
        for (i, (k, val)) in e.data.entries.iter().skip(page * 30).take(30).enumerate() {
            let key = k.clone();
            let value = val.clone();
            list = list.child(
                row()
                    .id(("term", i))
                    .flex_none()
                    .p_2()
                    .gap_3()
                    .cursor_pointer()
                    .when(e.selected.as_ref() == Some(k), |d| d.bg(t.tint))
                    .hover(|d| d.bg(t.raised))
                    .child(div().flex_1().min_w_0().truncate().child(key.clone()))
                    .child(div().flex_1().min_w_0().truncate().child(value.clone()))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(e) = &mut v.memory {
                            e.key = Input::new(key.clone(), cx);
                            e.value = Input::composer(cx);
                            e.value.update(cx, |f, _| f.set_text(value.clone()));
                            e.selected = Some(key.clone());
                            e.delete = false;
                            cx.notify()
                        }
                    })),
            );
        }
        column()
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_2()
            .child(
                row()
                    .gap_2()
                    .child(format!(
                        "Season {:02} · {} ({n})",
                        e.season,
                        if tm { "Translation memory" } else { "Glossary" }
                    ))
                    .child(div().flex_1())
                    .child(button(t, "prev", "‹", page > 0).on_click(cx.listener(
                        move |v, _, _, cx| {
                            if let Some(e) = &mut v.memory {
                                e.page = page.saturating_sub(1);
                                cx.notify()
                            }
                        },
                    )))
                    .child(format!("{} / {}", page + 1, n.saturating_sub(1) / 30 + 1))
                    .child(
                        button(t, "next", "›", n > (page + 1) * 30).on_click(cx.listener(
                            move |v, _, _, cx| {
                                if let Some(e) = &mut v.memory {
                                    e.page = page + 1;
                                    cx.notify()
                                }
                            },
                        )),
                    )
                    .child(
                        button(t, "close-memory", "Close", true).on_click(cx.listener(
                            |v, _, _, cx| {
                                v.memory = None;
                                cx.notify()
                            },
                        )),
                    ),
            )
            .child(list)
            .child(if tm {
                div().truncate().child(
                    e.selected
                        .clone()
                        .unwrap_or_else(|| "Select an entry to edit its translation".into()),
                )
            } else {
                div().child(e.key.clone())
            })
            .child(e.value.clone())
            .child(
                row()
                    .gap_2()
                    .child(primary(t, "save-term", "Save entry", self.idle()).on_click(
                        cx.listener(move |v, _, _, cx| {
                            if !v.idle() {
                                return;
                            }
                            if let Some(e) = &mut v.memory {
                                let key = if tm {
                                    e.selected.clone().unwrap_or_default()
                                } else {
                                    e.key.read(cx).text.trim().to_owned()
                                };
                                let value = e.value.read(cx).text.clone();
                                if key.is_empty() || value.trim().is_empty() {
                                    v.session.error =
                                        Some("Select or enter a source and a translation".into());
                                    cx.notify();
                                    return;
                                }
                                if e.data.entries.contains_key(&key)
                                    && e.selected.as_ref() != Some(&key)
                                {
                                    v.session.error =
                                        Some("Select the existing entry to edit it".into());
                                    cx.notify();
                                    return;
                                }
                                if let Some(old) = &e.selected {
                                    e.data.entries.remove(old);
                                }
                                e.data.entries.insert(key, value);
                                v.season_data(tm, true, cx)
                            }
                        }),
                    ))
                    .child(
                        button(
                            t,
                            "delete-term",
                            if e.delete {
                                "Confirm deletion"
                            } else {
                                "Delete"
                            },
                            e.selected.is_some(),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if !v.idle() {
                                return;
                            }
                            if let Some(e) = &mut v.memory
                                && let Some(k) = &e.selected
                            {
                                if !e.delete {
                                    e.delete = true;
                                    cx.notify();
                                    return;
                                }
                                e.data.entries.remove(k);
                                v.season_data(tm, true, cx)
                            }
                        })),
                    )
                    .when(!tm, |d| {
                        d.child(
                            button(t, "new-term", "New", true).on_click(
                                cx.listener(|v, _, _, cx| v.season_data(false, false, cx)),
                            ),
                        )
                    }),
            )
    }
}
