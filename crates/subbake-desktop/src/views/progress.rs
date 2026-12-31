use super::*;
use gpui::{Animation, AnimationExt, Hsla, linear_color_stop, linear_gradient, relative};
use std::time::Duration;
use subbake_app::{ProgressEvent, TaskState, queue::JobState, workspace::WorkspaceSnapshot};

fn counts(p: &ProgressEvent) -> Option<(u64, u64, String)> {
    if let Some(d) = &p.translation
        && d.segments_total > 0
    {
        return Some((d.segments_completed, d.segments_total, "subtitles".into()));
    }
    p.total
        .filter(|n| *n > 0)
        .map(|n| (p.current, n, format!("{:?}", p.unit).to_lowercase()))
}

fn cycle() -> Animation {
    Animation::new(Duration::from_millis(2400))
        .repeat_synced()
        .with_max_fps(24.)
}

// The highlight moves inside the fill. The trailing edge always represents
// the last reported count, even while a network request is in flight.
fn meter(t: Theme, ratio: Option<f32>, animate: bool, width: f32) -> Div {
    let track = div()
        .relative()
        .w(px(width))
        .min_w_0()
        .h(px(5.))
        .rounded_full()
        .bg(t.line);
    let Some(r) = ratio else {
        let slug = div()
            .absolute()
            .h_full()
            .rounded_full()
            .w(relative(0.26))
            .bg(t.accent.opacity(0.75));
        return if animate {
            track.child(slug.with_animation("waiting-meter", cycle(), |d, phase| {
                d.left(relative(
                    0.37 * (1. - (phase * std::f32::consts::TAU).cos()),
                ))
            }))
        } else {
            track.child(slug.left(relative(0.37)))
        };
    };
    if r <= 0. {
        return track;
    }
    let mut fill = div()
        .relative()
        .w(relative(r))
        .h_full()
        .rounded_full()
        .overflow_hidden()
        .bg(t.accent);
    if animate && r < 1. && width * r > 6. {
        let peak = Hsla {
            l: (t.accent.l + 0.13).min(1.),
            ..t.accent
        };
        let half = |from, to| {
            div().flex_1().h_full().bg(linear_gradient(
                90.,
                linear_color_stop(from, 0.),
                linear_color_stop(to, 1.),
            ))
        };
        let glow = row()
            .absolute()
            .h_full()
            .w(relative(0.60))
            .child(half(t.accent, peak))
            .child(half(peak, t.accent));
        // GPUI clips children to a rectangle. Leave both rounded caps exposed.
        fill = fill.child(
            div()
                .absolute()
                .left(px(2.5))
                .right(px(2.5))
                .h_full()
                .overflow_hidden()
                .child(glow.with_animation("task-wave", cycle(), |d, phase| {
                    d.left(relative(phase * 1.6 - 0.6))
                })),
        );
    }
    track.child(fill)
}

fn visible_range(len: usize, index: usize, limit: usize) -> std::ops::Range<usize> {
    let start = index
        .saturating_sub(limit / 2)
        .min(len.saturating_sub(limit));
    start..len.min(start + limit)
}

fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

impl Workspace {
    pub(super) fn close_details(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.details_opened.take().is_some();
        if open {
            cx.notify();
        }
        open
    }

    fn open_details(&mut self, cx: &mut Context<Self>) {
        let opened = std::time::Instant::now();
        self.details_opened = Some(opened);
        cx.notify();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let keep = this.update(cx, |view, cx| {
                    if view.details_opened == Some(opened) {
                        cx.notify();
                        true
                    } else {
                        false
                    }
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn details_panel(
        &self,
        width: f32,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let opened = self.details_opened?;
        let t = self.theme;

        let phase = if self.prefs.motion && !cx.reduce_motion() {
            (opened.elapsed().as_secs_f32() / 0.16).min(1.)
        } else {
            1.
        };
        if phase < 1. {
            window.request_animation_frame();
        }
        let reveal = 1. - (1. - phase).powi(3);
        let left = if width > 430. { 48. } else { 8. };
        let panel = column()
            .id("task-details")
            .absolute()
            .occlude()
            .left(px(left))
            .bottom(px(BAR_HEIGHT + 6. - (1. - reveal) * 10.))
            .opacity(reveal)
            .w(px(368_f32.min((width - left - 8.).max(0.))))
            .max_h((window.viewport_size().height - px(48.)).max(px(0.)))
            .overflow_y_scroll()
            .p_3()
            .gap_3()
            .bg(t.popover)
            .text_sm()
            .text_color(t.text)
            .border_1()
            .border_color(t.line)
            .rounded_lg()
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                v.close_details(cx);
            }));
        let queue = self
            .series
            .as_ref()
            .map(|s| &s.snapshot.queue)
            .filter(|q| q.running.is_some() || self.queue_waiting());
        let controls =
            queue.map(|q| {
                let pending = q.pending.len();
                let current = self.active.as_ref().map(|a| {
                    let d = a.details();
                    (d.elapsed, d.remaining)
                });
                let eta = q
                    .timing
                    .remaining(pending, current)
                    .map(clock)
                    .unwrap_or_else(|| "—".into());
                let enabled = q.enabled;
                let state = if enabled {
                    "Running"
                } else if q.running.is_some() {
                    "Pausing after this"
                } else {
                    "Paused"
                };
                column()
                    .flex_none()
                    .gap_2()
                    .child(
                        row()
                            .gap_2()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(state))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.muted)
                                    .child(format!("{pending} queued")),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .text_color(t.accent)
                                    .child(format!("Queue ETA  {eta}")),
                            ),
                    )
                    .child(
                        row()
                            .gap_2()
                            .child(
                                button(
                                    t,
                                    "queue-pause",
                                    if enabled {
                                        "Pause queue"
                                    } else {
                                        "Resume queue"
                                    },
                                    pending > 0,
                                )
                                .when(pending > 0, |b| {
                                    b.on_click(cx.listener(move |v, _, _, cx| {
                                        v.set_queue_enabled(!enabled, cx)
                                    }))
                                })
                                .flex_1()
                                .h(px(29.))
                                .text_xs(),
                            )
                            .child(
                                button(t, "queue-cancel", "Cancel queue", true)
                                    .flex_1()
                                    .h(px(29.))
                                    .text_xs()
                                    .text_color(t.danger)
                                    .on_click(cx.listener(|v, _, _, cx| v.cancel_queue(cx))),
                            ),
                    )
            });
        let Some(a) = &self.active else {
            return Some(panel.child(controls?));
        };
        let id = a.id;
        let stats = a.details();
        let stage = if a.cancelling {
            "Cancelling…"
        } else {
            match a.progress.as_ref().map(|p| p.stage.as_str()) {
                Some("PYTHON") => "Preparing Python 3.12",
                Some("VENV") => "Creating the speech environment",
                Some("PYTORCH") => "Installing PyTorch for CPU",
                Some("QWEN_PACKAGES") => "Installing Qwen dependencies",
                Some("IMPORT_QWEN") => "Checking the Qwen runtime",
                Some("DOWNLOAD") => "Downloading model weights",
                Some("TRANSLATE") => "Translating",
                Some("FINAL_REVIEW") => "Reviewing",
                _ => a.label,
            }
        };
        let subtitle = a
            .progress
            .as_ref()
            .and_then(counts)
            .map(|(n, total, unit)| format!("{n} / {total} {unit}"));
        let metric = |name: &'static str, value: String| {
            column()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().text_xs().text_color(t.muted).child(name))
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(value),
                )
        };
        let speed = stats
            .speed
            .map_or_else(|| "—".into(), |n| format!("{n:.1} subs/min"));
        let eta = stats
            .remaining
            .filter(|_| !a.cancelling)
            .map_or_else(|| "—".into(), clock);

        let cancel = if a.cancelling {
            "Cancelling…"
        } else if self
            .series
            .as_ref()
            .is_some_and(|s| s.snapshot.queue.running.is_some())
        {
            "Cancel episode"
        } else {
            "Cancel task"
        };
        Some(
            panel
                .child(
                    row()
                        .gap_2()
                        .child(div().size(px(7.)).rounded_full().bg(t.accent))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(stage))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(t.muted)
                                .child(a.subject.clone().unwrap_or_default()),
                        )
                        .child(
                            tool(t, "close-details")
                                .size(px(24.))
                                .child(icon("x", t.muted).size(px(14.)))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.close_details(cx);
                                })),
                        ),
                )
                .child(
                    column()
                        .rounded_md()
                        .bg(t.bg)
                        .p_3()
                        .gap_3()
                        .when(a.translation, |d| {
                            d.child(
                                row()
                                    .gap_2()
                                    .child(metric("Translation speed", speed))
                                    .child(metric("Elapsed", clock(stats.elapsed))),
                            )
                            .child(
                                row()
                                    .gap_2()
                                    .child(metric("Estimated time left", eta))
                                    .child(metric("Retries", stats.retries.to_string())),
                            )
                        })
                        .when(!a.translation, |d| {
                            d.child(row().child(metric("Elapsed", clock(stats.elapsed))))
                        }),
                )
                .child(
                    row()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(t.muted)
                                .child(subtitle.unwrap_or_else(|| "Waiting for progress…".into())),
                        )
                        .child(
                            button(t, "cancel-task-details", cancel, !a.cancelling)
                                .h(px(28.))
                                .text_xs()
                                .text_color(t.danger)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(a) =
                                        v.active.as_mut().filter(|a| a.id == id && !a.cancelling)
                                    {
                                        a.cancel();
                                        cx.notify();
                                    }
                                })),
                        ),
                )
                .when_some(controls, |d, c| {
                    d.child(div().h(px(1.)).bg(t.line)).child(c)
                }),
        )
    }

    pub(super) fn queue_waiting(&self) -> bool {
        self.active.is_none()
            && self
                .series
                .as_ref()
                .is_some_and(|s| !s.snapshot.queue.pending.is_empty())
    }
    pub(super) fn paused_queue_trigger(&self, cx: &Context<Self>) -> impl IntoElement {
        let open = self.details_opened.is_some();
        button(self.theme, "paused-queue", "Queue paused", true)
            .h(px(25.))
            .text_xs()
            .text_color(self.theme.accent)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |v, _, _, cx| {
                    if open {
                        v.close_details(cx);
                    } else {
                        v.open_details(cx);
                    }
                    cx.stop_propagation();
                }),
            )
    }
    pub(super) fn show_queue(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = &mut self.series {
            s.snapshot.collapsed = false;
            self.files_view = false;
            self.queue_view = true;
            self.persist();
            cx.notify();
        }
    }

    fn season_meter(
        &self,
        a: &WorkspaceSnapshot,
        width: f32,
        animate: bool,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let id = a.queue.running.as_ref()?;
        let running = a.episodes.iter().find(|e| &e.id == id)?;
        let season = running.season;
        let episodes = a
            .episodes
            .iter()
            .filter(|e| e.season == season)
            .collect::<Vec<_>>();
        let current = episodes.iter().position(|e| &e.id == id)?;
        let done = episodes
            .iter()
            .filter(|e| e.state == JobState::Completed)
            .count();
        let t = self.theme;
        let mut strip = row().gap(px(3.));
        let range = visible_range(
            episodes.len(),
            current,
            if width >= 1020. { 20 } else { 12 },
        );
        if range.start > 0 {
            strip = strip.child("…");
        }
        for e in &episodes[range.clone()] {
            let block = div().w(px(6.)).h(px(9.)).rounded(px(1.5));
            strip = match e.state {
                JobState::Running if animate => strip.child(block.bg(t.warning).with_animation(
                    "episode-pulse",
                    cycle(),
                    |d, p| d.opacity(0.8 + 0.2 * (p * std::f32::consts::TAU).cos()),
                )),
                JobState::Running => strip.child(block.bg(t.warning)),
                JobState::Failed(_) => strip.child(block.bg(t.danger)),
                JobState::Completed => strip.child(block.bg(t.accent)),
                JobState::Cancelled => strip.child(block.border_1().border_color(t.muted)),
                JobState::Pending => strip.child(block.bg(t.line)),
            };
        }
        if range.end < episodes.len() {
            strip = strip.child("…");
        }
        let label = if width >= 950. {
            format!("Season {season:02}  ·  {done}/{}", episodes.len())
        } else {
            format!("{done}/{}", episodes.len())
        };
        let hint = format!(
            "Open queue  ·  Season {season:02}  ·  {done}/{} done  ·  {} queued",
            episodes.len(),
            a.queue.pending.len()
        );
        Some(
            row()
                .id("progress-queue")
                .gap_2()
                .flex_none()
                .cursor_pointer()
                .rounded_md()
                .px_1()
                .h(px(24.))
                .hover(move |d| d.bg(t.raised))
                .child(label)
                .tooltip(move |_, cx| cx.new(|_| dock::Hint(t, hint.clone())).into())
                .when(width >= 760., |d| d.child(strip))
                .on_click(cx.listener(|v, _, _, cx| v.show_queue(cx))),
        )
    }

    pub(super) fn task_progress(&self, active: &Active, width: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let p = active.progress.as_ref();
        let animate = self.prefs.motion
            && !cx.reduce_motion()
            && !active.cancelling
            && p.is_none_or(|e| {
                matches!(
                    e.state,
                    TaskState::Running | TaskState::Pending | TaskState::Resuming
                )
            });
        let series = self
            .series
            .as_ref()
            .map(|s| &s.snapshot)
            .filter(|a| a.queue.running.is_some());
        let id = series.and_then(|a| a.queue.running.as_deref());
        let label = if active.cancelling {
            "Cancelling…"
        } else if id.is_some() && p.is_some_and(|e| e.translation.is_some()) {
            "Translating"
        } else {
            active.label
        };
        let count = p.and_then(counts);
        let ratio = count
            .as_ref()
            .map(|(n, total, _)| (*n as f32 / *total as f32).min(1.));
        let detail = count
            .map(|(n, total, unit)| format!("{n} / {total} {unit}"))
            .or_else(|| p.map(|e| e.stage.replace('_', " ")))
            .unwrap_or_else(|| "Preheating…".into());
        let wide = width >= if series.is_some() { 950. } else { 750. };
        let was_open = self.details_opened.is_some();
        let trigger = row()
            .id("task-meter")
            .cursor_pointer()
            .rounded_md()
            .h(px(26.))
            .hover(move |d| d.bg(t.raised))
            .when(was_open, |d| d.bg(t.raised))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |v, _, _, cx| {
                    if was_open {
                        v.close_details(cx);
                    } else {
                        v.open_details(cx);
                    }
                    cx.stop_propagation();
                }),
            )
            .min_w_0()
            .gap_2()
            .child(div().min_w_0().truncate().text_color(t.text).child(label))
            .when_some(id, |d, id| {
                d.child(div().flex_none().text_color(t.accent).child(id.to_owned()))
            })
            .child(meter(t, ratio, animate, if wide { 196. } else { 112. }))
            .when(wide, |d| d.child(div().min_w_0().truncate().child(detail)))
            .when_some(ratio, |d, r| {
                d.child(div().flex_none().text_color(t.accent).child(format!(
                    "{:.0}%",
                    if r < 1. { (r * 100.).min(99.) } else { 100. }
                )))
            });
        let mut content = row().flex_1().min_w_0().child(trigger);
        if width >= 610.
            && let Some(a) = series
            && let Some(strip) = self.season_meter(a, width, animate, cx)
        {
            content = content.child(div().flex_1()).child(strip);
        }
        content
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use subbake_app::{ProgressUnit, TaskKind};
    #[test]
    fn elapsed_time_switches_to_hours() {
        assert_eq!(clock(Duration::from_secs(0)), "00:00");
        assert_eq!(clock(Duration::from_secs(3599)), "59:59");
        assert_eq!(clock(Duration::from_secs(3662)), "1:01:02");
    }
    #[test]
    fn long_seasons_keep_the_running_episode_visible() {
        assert_eq!(visible_range(8, 7, 12), 0..8);
        assert_eq!(visible_range(24, 0, 12), 0..12);
        assert_eq!(visible_range(24, 14, 12), 8..20);
        assert_eq!(visible_range(24, 23, 12), 12..24);
    }
    #[test]
    fn unknown_and_empty_totals_do_not_show_a_percentage() {
        for total in [None, Some(0), Some(42)] {
            let event = ProgressEvent::running(
                TaskKind::Translation,
                "translate",
                0,
                total,
                ProgressUnit::Lines,
            );
            assert_eq!(
                counts(&event).map(|(_, total, _)| total),
                total.filter(|n| *n > 0)
            );
        }
    }
}
