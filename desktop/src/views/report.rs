use super::*;
use subbake_app::inspection::{ProjectConsistencyIssue, ProjectReport, inspect_season};
impl Workspace {
    pub(super) fn inspect_season(&mut self, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        let Some(w) = &self.series else { return };
        let Some(season) = w
            .snapshot
            .episodes
            .iter()
            .find(|e| Some(&e.id) == w.snapshot.current.as_ref())
            .map(|e| e.season)
        else {
            return;
        };
        let root = w.root.clone();
        let entries = w.snapshot.episodes.clone();
        self.picking = true;
        let id = self.preview_id;
        let task = cx
            .background_executor()
            .spawn(async move { inspect_season(&root, &entries, season) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |v, cx| {
                v.picking = false;
                if v.preview_id == id {
                    match result {
                        Ok(report) => {
                            v.memory = None;
                            v.report = Some(report);
                        }
                        Err(e) => v.session.error = Some(tasks::message(&e)),
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn report_panel(&self, r: &ProjectReport, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &r.summary;
        let mut list = column()
            .id("season-report")
            .overflow_y_scroll()
            .min_h_0()
            .gap_2();
        for issue in &r.consistency_issues {
            let details = match issue {
                ProjectConsistencyIssue::SegmentAlignment {
                    source_path,
                    source_segments,
                    output_segments,
                    ..
                } => format!(
                    "{source_path} · {source_segments} original / {output_segments} translated"
                ),
                ProjectConsistencyIssue::DivergentTranslation {
                    source_text,
                    occurrences,
                    ..
                } => {
                    let mut text = source_text.clone();
                    for o in occurrences {
                        text.push_str(&format!(
                            "\n{} · #{}   {}",
                            o.source_path, o.segment_id, o.translation
                        ));
                    }
                    text
                }
            };
            list = list.child(
                div()
                    .flex_none()
                    .rounded(px(t.radius))
                    .p_2()
                    .bg(t.tint)
                    .child(details),
            );
        }
        for (i, file) in r.files.iter().enumerate() {
            let path = PathBuf::from(&file.source_path);
            let errors =
                file.source_quality.errors + file.output_quality.as_ref().map_or(0, |q| q.errors);
            let warnings = file.source_quality.warnings
                + file.output_quality.as_ref().map_or(0, |q| q.warnings);
            list = list.child(
                row()
                    .id(("report", i))
                    .flex_none()
                    .gap_2()
                    .p_2()
                    .cursor_pointer()
                    .hover(|b| b.bg(t.raised))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(file.source_path.clone()),
                    )
                    .child(format!("{errors} errors · {warnings} warnings →"))
                    .on_click(cx.listener(move |v, _, _, cx| v.jump_path(&path, 0, cx))),
            );
        }
        column().flex_1().min_w_0().p_4().gap_3()
            .child(row().justify_between().child(format!("{} · Quality report",r.root))
                .child(button(t,"close-report","Close",true).on_click(cx.listener(|v,_,_,cx|{v.report=None;cx.notify()}))))
            .child(format!("{} subtitle files · {} cues · {} errors · {} warnings · {} conflicts",s.files,s.segments,s.qa_errors,s.qa_warnings,s.consistency_issues))
            .child(div().text_xs().text_color(t.muted).child("Current subtitle pairs only. Bilingual files are excluded from translation comparisons."))
            .child(list)
    }
}
