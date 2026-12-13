//! Local design preview. No live session, document access or write actions.
use super::*;

impl Workspace {
    pub(super) fn agent_panel(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let header = row()
            .px_4()
            .gap_2()
            .h(px(56.))
            .flex_none()
            .border_b_1()
            .border_color(t.line)
            .child(icon("star", t.accent))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Agent"),
            )
            .child(div().text_xs().text_color(t.muted).child("Preview"))
            .child(div().flex_1())
            .children(["plus", "hist"].map(|k| div().px_2().opacity(0.5).child(icon(k, t.muted))))
            .child(
                tool(t, "close-agent")
                    .child(icon("x", t.muted))
                    .on_click(cx.listener(|v, _, _, cx| v.toggle_agent(cx))),
            );
        let conversation=column().id(("conversation",self.review as usize)).flex_1().min_h_0().overflow_y_scroll().p_5().gap_5().text_base().line_height(px(23.))
            .child(div().ml_7().bg(t.raised).rounded_xl().p_3().flex_none().child("Can you make the ferry scene sound more natural in Chinese? Keep the timing intact."))
            .child(row().gap_2().flex_none().font_weight(FontWeight::SEMIBOLD).child(icon("star",t.accent)).child("SubBake"))
            .child(row().gap_2().flex_none().text_sm().text_color(t.muted).child(icon("check",t.accent)).child("Reviewed subtitles 70–80"))
            .child(if self.review {self.review_preview(cx)}else{self.chat_preview(cx)});
        let composer = column()
            .flex_none()
            .m_4()
            .p_3()
            .rounded_xl()
            .bg(t.raised)
            .border_1()
            .border_color(t.line)
            .gap_4()
            .child(
                row()
                    .gap_2()
                    .child(icon("file", t.muted))
                    .child("The Crossing.srt")
                    .child(div().text_color(t.muted).text_xs().child("Sample")),
            )
            .child(div().text_color(t.muted).text_base().child("Ask SubBake…"))
            .child(
                row()
                    .gap_2()
                    .text_color(t.muted)
                    .opacity(0.65)
                    .child(icon("plus", t.muted))
                    .child("Default model")
                    .child(icon("down", t.muted))
                    .child(div().flex_1())
                    .child("Ask first")
                    .child(icon("down", t.muted))
                    .child(
                        row()
                            .justify_center()
                            .size(px(34.))
                            .bg(t.accent)
                            .rounded_lg()
                            .child(icon("up", t.bg)),
                    ),
            );
        column()
            .w(px(400.))
            .h_full()
            .flex_none()
            .bg(t.panel)
            .border_l_1()
            .border_color(t.line)
            .child(header)
            .child(conversation)
            .child(composer)
    }
    fn chat_preview(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        column().gap_5().flex_none().child("The scene feels like a quiet memory. I’d soften two lines so they sound more like spoken Chinese.")
        .children([
            ("#75","I remember the sound of the ferry.","The original mentions the ferry, but not its horn. I’d leave that detail open."),
            ("#79","Funny how a place can bring it all back.","A shorter phrase would feel less formal than the current translation.")
        ].map(|(id,quote,note)|column().pl_3().border_l_2().border_color(t.tint).gap_1().child(div().text_color(t.accent).child(id)).child(quote).child(div().text_sm().text_color(t.muted).child(note))))
        .child(button(t,"see-edits","Preview two edits  →",true).bg(t.tint).text_color(t.accent).self_start().on_click(cx.listener(|v,_,_,cx|{v.review=true;cx.notify();})))
    }
    fn review_preview(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        column()
            .flex_none()
            .gap_3()
            .child(
                "Two wording changes are ready for review. Timing and line breaks stay the same.",
            )
            .child(
                column()
                    .bg(t.bg)
                    .rounded_lg()
                    .border_1()
                    .border_color(t.line)
                    .child(
                        row()
                            .justify_between()
                            .p_3()
                            .child("Proposed edits")
                            .child(div().text_sm().text_color(t.warning).child("2 pending")),
                    )
                    .children(
                        [
                            (
                                "#75",
                                "00:04:17.120",
                                "我还记得渡轮的汽笛声。",
                                "我还记得渡轮的声音。",
                            ),
                            (
                                "#79",
                                "00:04:33.120",
                                "真奇妙，故地重游，一切又回来了。",
                                "真奇怪，一回来就全想起来了。",
                            ),
                        ]
                        .map(|(id, time, old, new)| {
                            column()
                                .border_t_1()
                                .border_color(t.line)
                                .child(
                                    row()
                                        .gap_3()
                                        .px_3()
                                        .py_2()
                                        .text_sm()
                                        .text_color(t.muted)
                                        .child(div().text_color(t.accent).child(id))
                                        .child(time),
                                )
                                .child(
                                    div()
                                        .px_3()
                                        .py_1()
                                        .bg(t.danger.opacity(0.10))
                                        .text_color(t.danger)
                                        .child(format!("−   {old}")),
                                )
                                .child(
                                    div()
                                        .px_3()
                                        .py_1()
                                        .bg(t.tint)
                                        .text_color(t.accent)
                                        .child(format!("+   {new}")),
                                )
                        }),
                    )
                    .child(
                        row()
                            .justify_between()
                            .p_3()
                            .child(button(t, "reject-preview", "Reject", false))
                            .child(primary(t, "accept-preview", "Accept 2 edits", false)),
                    ),
            )
            .child(
                tool(t, "back-preview")
                    .text_sm()
                    .text_color(t.accent)
                    .child("← Back to conversation")
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.review = false;
                        cx.notify();
                    })),
            )
    }
}
