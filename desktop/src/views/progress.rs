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

impl Workspace {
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
        let mut content = row()
            .flex_1()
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
