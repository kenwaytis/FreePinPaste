use crate::translation::TranslationConfig;
use anyhow::{Context, Result};
use gpui::{App, Task};

/// Resolve the key only for this endpoint. A typed but unsaved key is usable to list models.
pub(super) fn request<T: Send + 'static>(
    config: TranslationConfig,
    typed_key: String,
    cx: &App,
    send: impl FnOnce(&TranslationConfig, &str) -> Result<T> + Send + 'static,
) -> Result<Task<Result<T>>> {
    let id = config.credential_id()?;
    let read = typed_key.is_empty().then(|| cx.read_credentials(&id));
    Ok(cx.spawn(async move |_| {
        let key = if let Some(read) = read {
            let (_, bytes) = read
                .await
                .context("请在设置中填写 API Key，并确认系统凭据库已解锁")?
                .context("请在设置中填写并保存 API Key")?;
            String::from_utf8(bytes).context("API Key 编码无效")?
        } else {
            typed_key
        };
        blocking::unblock(move || send(&config, &key)).await
    }))
}
