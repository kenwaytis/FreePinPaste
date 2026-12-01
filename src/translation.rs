use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{ops::Range, time::Duration};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    #[default]
    OpenAi,
    DeepSeek,
    Custom,
}
impl Provider {
    pub const ALL: [Self; 3] = [Self::OpenAi, Self::DeepSeek, Self::Custom];
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::DeepSeek => "DeepSeek",
            Self::Custom => "自定义 OpenAI 兼容服务",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TranslationConfig {
    pub provider: Provider,
    pub custom_base_url: String,
    pub model: String,
    pub target_language: String,
}
impl Default for TranslationConfig {
    fn default() -> Self {
        Self {
            provider: Provider::OpenAi,
            custom_base_url: String::new(),
            model: String::new(),
            target_language: "简体中文".into(),
        }
    }
}
impl TranslationConfig {
    pub fn base_url(&self) -> Result<String> {
        let raw = match self.provider {
            Provider::OpenAi => "https://api.openai.com/v1",
            Provider::DeepSeek => "https://api.deepseek.com/v1",
            Provider::Custom => self.custom_base_url.trim(),
        };
        let url =
            url::Url::parse(raw).context("请填写完整的 API 基础地址（含协议和所需的 /v1）")?;
        ensure!(
            url.host().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            "API 基础地址不能包含凭据、查询参数或片段"
        );
        let local = match url.host() {
            Some(url::Host::Domain("localhost")) => true,
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        ensure!(
            url.scheme() == "https" || (local && url.scheme() == "http"),
            "API 地址必须使用 HTTPS（本机服务可使用 HTTP）"
        );
        Ok(url.as_str().trim_end_matches('/').into())
    }
    pub fn credential_id(&self) -> Result<String> {
        Ok(format!(
            "{}/{:?}/{}",
            crate::APP_ID,
            self.provider,
            self.base_url()?
        ))
    }
}

pub enum Input {
    Translate(String),
    Dictionary {
        selection: String,
        paragraph: String,
    },
}
impl Input {
    pub fn from_selection(text: &str, selected: Range<usize>, dictionary: bool) -> Result<Self> {
        let part = text.get(selected.clone()).context("无效的文字选区")?;
        if !dictionary {
            let input = if selected.is_empty() { text } else { part };
            ensure!(!input.trim().is_empty(), "没有可翻译的文字");
            return Ok(Self::Translate(input.into()));
        }
        ensure!(!part.trim().is_empty(), "请先选中要查询的词或短语");
        // OCR uses blank lines as paragraph boundaries, not every visual line break.
        let mut start = 0;
        let mut offset = 0;
        for line in text.split_inclusive('\n') {
            if line.trim().is_empty() {
                if selected.end <= offset {
                    break;
                }
                ensure!(
                    selected.start >= offset + line.len(),
                    "请在同一段落中选择词或短语"
                );
                start = offset + line.len();
            }
            offset += line.len();
        }
        Ok(Self::Dictionary {
            selection: part.trim().into(),
            paragraph: text[start..offset].trim().into(),
        })
    }
    fn messages(&self, target: &str) -> serde_json::Value {
        let (system, user) = match self {
            Self::Translate(text) => (include_str!("translation/translate.txt"), text.clone()),
            Self::Dictionary {
                selection,
                paragraph,
            } => (
                include_str!("translation/dictionary.txt"),
                json!({"Selection":selection,"Paragraphs":paragraph}).to_string(),
            ),
        };
        json!([{"role":"system","content":system.replace("{{targetLanguage}}", target)}, {"role":"user","content":user}])
    }
}

#[derive(Deserialize)]
pub struct Entry {
    #[serde(rename = "词条")]
    pub term: String,
    #[serde(rename = "音标")]
    pub phonetic: String,
    #[serde(rename = "词性")]
    pub pos: String,
    #[serde(rename = "释义")]
    pub definition: String,
    #[serde(rename = "句子")]
    pub sentence: String,
    #[serde(rename = "句中词形")]
    forms: String,
    #[serde(rename = "句子翻译")]
    pub sentence_translation: String,
    #[serde(rename = "记忆技巧")]
    pub tips: String,
    #[serde(rename = "难度")]
    pub level: String,
}
impl Entry {
    pub fn highlights(&self) -> Vec<Range<usize>> {
        #[derive(Deserialize)]
        struct Quote {
            text: String,
        }
        let quotes = serde_json::from_str::<Vec<Quote>>(&self.forms).unwrap_or_default();
        let mut offset = 0;
        quotes
            .into_iter()
            .filter(|q| !q.text.is_empty())
            .filter_map(|q| {
                let start = offset + self.sentence[offset..].find(&q.text)?;
                offset = start + q.text.len();
                Some(start..offset)
            })
            .collect()
    }
}
pub enum Output {
    Translation(String),
    Dictionary(Entry),
}

fn agent(base: &str) -> ureq::Agent {
    let mut builder = ureq::Agent::config_builder();
    // Plain HTTP is allowed only on loopback. Never forward its bearer token via a proxy.
    if base.starts_with("http://") {
        builder = builder.proxy(None);
    }
    builder
        .timeout_global(Some(Duration::from_secs(90)))
        .max_redirects(0)
        .build()
        .into()
}
pub fn models(config: &TranslationConfig, key: &str) -> Result<Vec<String>> {
    #[derive(Deserialize)]
    struct Models {
        data: Vec<Model>,
    }
    #[derive(Deserialize)]
    struct Model {
        id: String,
    }
    let base = config.base_url()?;
    let mut response = agent(&base)
        .get(format!("{base}/models"))
        .header("Authorization", format!("Bearer {key}"))
        .call()?;
    let list: Models = response
        .body_mut()
        .read_json()
        .context("无法读取渠道的模型列表，可直接填写模型 ID")?;
    let mut ids: Vec<_> = list
        .data
        .into_iter()
        .map(|m| m.id)
        .filter(|id| !id.is_empty())
        .collect();
    ids.sort();
    ids.dedup();
    ensure!(!ids.is_empty(), "渠道未返回模型，可直接填写模型 ID");
    Ok(ids)
}
pub fn run(config: &TranslationConfig, key: &str, input: Input) -> Result<Output> {
    #[derive(Deserialize)]
    struct Completion {
        choices: Vec<Choice>,
    }
    #[derive(Deserialize)]
    struct Choice {
        message: Message,
        finish_reason: Option<String>,
    }
    #[derive(Deserialize)]
    struct Message {
        content: Option<String>,
    }
    let payload = json!({"model":config.model,"messages":input.messages(&config.target_language)});
    let base = config.base_url()?;
    let mut response = agent(&base)
        .post(format!("{base}/chat/completions"))
        .header("Authorization", format!("Bearer {key}"))
        .send_json(payload)?;
    let completion: Completion = response
        .body_mut()
        .read_json()
        .context("渠道未返回 Chat Completions 响应")?;
    let choice = completion
        .choices
        .into_iter()
        .next()
        .context("渠道未返回结果")?;
    if choice.finish_reason.as_deref() == Some("length") {
        bail!("模型输出被截断，请缩短选区或更换模型");
    }
    let content = choice
        .message
        .content
        .filter(|s| !s.trim().is_empty())
        .context("模型返回了空内容")?;
    match input {
        Input::Translate(_) => Ok(Output::Translation(content)),
        Input::Dictionary { .. } => {
            let raw = content.trim();
            let raw = raw
                .strip_prefix("```json")
                .or_else(|| raw.strip_prefix("```"))
                .and_then(|s| s.strip_suffix("```"))
                .unwrap_or(raw);
            Ok(Output::Dictionary(
                serde_json::from_str(raw.trim())
                    .context("词典结果不是包含九个字段的 JSON 对象，请重试或更换模型")?,
            ))
        }
    }
}
