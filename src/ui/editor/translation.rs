use super::*;
use crate::{
    translation::{Input as ModelInput, Output},
    ui::button,
};
use gpui_component::input::RopeExt;

#[derive(Default)]
pub(super) enum ResultView {
    #[default]
    Empty,
    Loading(&'static str),
    Error(String),
    Ready(Output),
}
impl Editor {
    pub(super) fn reset_result(&mut self) {
        self.model_generation += 1;
        self.model_result = ResultView::Empty;
    }
    pub(super) fn model_action(
        &mut self,
        dictionary: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || matches!(self.model_result, ResultView::Loading(_)) {
            return;
        }
        let input = self.text.update(cx, |s, cx| {
            let selected = s
                .selected_text_range(false, window, cx)
                .map(|s| s.range)
                .unwrap_or_default();
            let text = s.text();
            let range = text.offset_utf16_to_offset(selected.start)
                ..text.offset_utf16_to_offset(selected.end);
            ModelInput::from_selection(&s.value(), range, dictionary)
        });
        let config = cx.global::<State>().config.translation.clone();
        let request = input.and_then(|input| {
            anyhow::ensure!(
                !config.model.is_empty(),
                "请先在设置中填写 API Key 和模型 ID"
            );
            crate::ui::model_request::request(config, String::new(), cx, move |config, key| {
                crate::translation::run(config, key, input)
            })
        });
        match request {
            Err(e) => self.model_result = ResultView::Error(format!("{e:#}")),
            Ok(task) => {
                self.model_result = ResultView::Loading(if dictionary {
                    "正在查词…"
                } else {
                    "正在翻译…"
                });
                let generation = self.model_generation;
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |this, cx| {
                        if this.model_generation != generation || this.panel != Some(Panel::Ocr) {
                            return;
                        }
                        this.model_result = match result {
                            Ok(out) => ResultView::Ready(out),
                            Err(e) => ResultView::Error(format!("请求失败：{e:#}")),
                        };
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }
    pub(super) fn model_result_view(&self, cx: &Context<Self>) -> Div {
        let view = div().flex().flex_col().gap_2().text_size(px(14.));
        match &self.model_result {
            ResultView::Empty => view,
            ResultView::Loading(s) => view.child(*s),
            ResultView::Error(s) => view.text_color(rgb(0x9b402c)).child(s.clone()),
            ResultView::Ready(Output::Translation(text)) => view
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child("译文")
                        .child(button("copy-translation", "复制译文").on_click(cx.listener(
                            |this, _, _, cx| {
                                if let ResultView::Ready(Output::Translation(text)) =
                                    &this.model_result
                                {
                                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                                    this.message = "译文已复制".into();
                                    cx.notify();
                                }
                            },
                        ))),
                )
                .child(text.clone()),
            ResultView::Ready(Output::Dictionary(e)) => {
                let marks = e.highlights().into_iter().map(|r| {
                    (
                        r,
                        HighlightStyle {
                            font_weight: Some(FontWeight::BOLD),
                            color: Some(rgb(0x1671b4).into()),
                            ..Default::default()
                        },
                    )
                });
                view.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .child(format!(
                            "{}  {}",
                            e.term,
                            if e.phonetic.is_empty() {
                                "（音标未知）"
                            } else {
                                &e.phonetic
                            }
                        )),
                )
                .child(format!("{}  {}", e.pos, e.definition))
                .when(!e.sentence.is_empty(), |d| {
                    d.child(StyledText::new(e.sentence.clone()).with_highlights(marks))
                })
                .when(!e.sentence_translation.is_empty(), |d| {
                    d.child(e.sentence_translation.clone())
                })
                .when(!e.tips.is_empty(), |d| {
                    d.child(format!("记忆技巧\n{}", e.tips))
                })
                .when(!e.level.is_empty(), |d| {
                    d.child(format!("难度：{}", e.level))
                })
            }
        }
    }
}
