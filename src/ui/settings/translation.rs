use super::{button, field};
use crate::translation::{self, Provider, TranslationConfig};
use gpui::{prelude::*, *};
use gpui_component::{
    input::{InputEvent, InputState},
    select::{Select, SelectEvent, SelectItem, SelectState},
};

impl SelectItem for Provider {
    type Value = Self;
    fn title(&self) -> SharedString {
        self.label().into()
    }
    fn value(&self) -> &Self {
        self
    }
}

pub(super) struct Form {
    provider: Entity<SelectState<Vec<Provider>>>,
    base: Entity<InputState>,
    key: Entity<InputState>,
    model: Entity<InputState>,
    language: Entity<InputState>,
    choices: Entity<SelectState<Vec<String>>>,
    show_choices: bool,
    loading: bool,
    generation: u64,
    note: String,
}
impl Form {
    pub fn new(c: TranslationConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let provider = cx.new(|cx| {
            let mut s = SelectState::new(Provider::ALL.to_vec(), None, window, cx);
            s.set_selected_value(&c.provider, window, cx);
            s
        });
        let choices = cx.new(|cx| SelectState::new(Vec::<String>::new(), None, window, cx));
        let base = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://example.com/v1")
                .default_value(c.custom_base_url)
        });
        let key = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("留空使用此渠道已保存的 Key")
        });
        let model = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("输入模型 ID，或从列表选择")
                .default_value(c.model)
        });
        let language = cx.new(|cx| InputState::new(window, cx).default_value(c.target_language));
        cx.subscribe_in(&choices, window, |this, _, event, window, cx| {
            if let SelectEvent::Confirm(Some(id)) = event {
                this.model
                    .update(cx, |s, cx| s.set_value(id.clone(), window, cx));
            }
        })
        .detach();
        let mut previous = c.provider;
        cx.subscribe_in(
            &provider,
            window,
            move |this, _, event: &SelectEvent<Vec<Provider>>, window, cx| {
                if let SelectEvent::Confirm(Some(next)) = event
                    && *next != previous
                {
                    previous = *next;
                    this.reset_endpoint(window, cx);
                    this.model.update(cx, |s, cx| s.set_value("", window, cx));
                }
            },
        )
        .detach();
        cx.subscribe_in(&base, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.reset_endpoint(window, cx);
            }
        })
        .detach();
        Self {
            provider,
            base,
            key,
            model,
            language,
            choices,
            show_choices: false,
            loading: false,
            generation: 0,
            note: String::new(),
        }
    }
    fn reset_endpoint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_key(window, cx);
        self.generation += 1;
        self.loading = false;
        self.show_choices = false;
        self.note.clear();
        cx.notify();
    }
    pub fn clear_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.key.update(cx, |s, cx| s.set_value("", window, cx));
    }
    pub fn key(&self, cx: &App) -> String {
        self.key.read(cx).value().trim().into()
    }
    pub fn config(&self, cx: &App) -> TranslationConfig {
        TranslationConfig {
            provider: self
                .provider
                .read(cx)
                .selected_value()
                .copied()
                .unwrap_or_default(),
            custom_base_url: self.base.read(cx).value().trim().into(),
            model: self.model.read(cx).value().trim().into(),
            target_language: self.language.read(cx).value().trim().into(),
        }
    }
    fn fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        match crate::ui::model_request::request(
            self.config(cx),
            self.key(cx),
            cx,
            translation::models,
        ) {
            Err(e) => self.note = format!("{e:#}"),
            Ok(task) => {
                self.loading = true;
                self.note.clear();
                self.show_choices = false;
                let generation = self.generation;
                cx.spawn_in(window, async move |this, cx| {
                    let result = task.await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        if this.generation != generation {
                            return;
                        }
                        this.loading = false;
                        match result {
                            Ok(ids) => {
                                this.choices.update(cx, |s, cx| {
                                    s.set_items(ids, window, cx);
                                    s.set_selected_index(None, window, cx);
                                });
                                this.show_choices = true;
                            }
                            Err(e) => this.note = format!("模型列表获取失败，可手填模型 ID：{e:#}"),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }
}
impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(white())
            .rounded_lg()
            .border_1()
            .border_color(rgb(0xe3e9ef))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("OCR 翻译与词典"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .child("仅点击翻译或词典时发送文字，不上传截图。Key 保存在系统凭据库。"),
            )
            .child(Select::new(&self.provider))
            .when(
                self.provider.read(cx).selected_value() == Some(&Provider::Custom),
                |d| d.child(field("API 基础地址", &self.base)),
            )
            .child(field("API Key", &self.key))
            .child(field("模型 ID", &self.model))
            .child(
                button(
                    "fetch-models",
                    if self.loading {
                        "正在拉取…"
                    } else {
                        "拉取模型列表"
                    },
                )
                .on_click(cx.listener(|s, _, w, cx| s.fetch(w, cx))),
            )
            .when(self.show_choices, |d| {
                d.child(Select::new(&self.choices).placeholder("选择模型"))
            })
            .when(!self.note.is_empty(), |d| {
                d.child(div().text_size(px(12.)).child(self.note.clone()))
            })
            .child(field("目标语言", &self.language))
    }
}
