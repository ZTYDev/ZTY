use reqwest::Client;
use serde::Deserialize;
use std::time::Duration;

// uapis.cn 翻译 API
// 文档: https://uapis.cn/docs/api-reference/post-translate-text
const UAPIS_TRANSLATE_URL: &str = "https://uapis.cn/api/v1/translate/text";
fn uapis_api_key() -> String {
    std::env::var("ZTY_UAPIS_API_KEY").unwrap_or_default()
}

pub struct TranslateClient {
    client: Client,
}

#[derive(Deserialize)]
struct TranslateResponse {
    #[serde(default)]
    #[serde(alias = "translated_text")]
    #[serde(alias = "translate")]
    translate: Option<String>,
}

impl TranslateClient {
    pub fn new() -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .expect("Failed to build translate client");
        TranslateClient { client }
    }

    /// 翻译文本到指定语言
    /// to_lang: 目标语言代码 (如 "en", "zh")
    pub async fn translate(&self, text: &str, to_lang: &str) -> Result<String, String> {
        if text.trim().is_empty() {
            return Ok(text.to_string());
        }

        let api_key = uapis_api_key();
        if api_key.is_empty() {
            return Err("未配置翻译 API Key（环境变量 ZTY_UAPIS_API_KEY）".to_string());
        }

        let response = self
            .client
            .post(UAPIS_TRANSLATE_URL)
            .header("Authorization", format!("Bearer {}", api_key))
            .header("Content-Type", "application/json")
            .query(&[("to_lang", to_lang)])
            .json(&serde_json::json!({ "text": text }))
            .send()
            .await
            .map_err(|e| format!("翻译请求失败: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("翻译API返回错误 {}: {}", status, body));
        }

        let data: TranslateResponse = response
            .json()
            .await
            .map_err(|e| format!("解析翻译响应失败: {}", e))?;

        data.translate
            .ok_or_else(|| "翻译响应缺少 translate 字段".to_string())
    }

    /// 检测文本是否包含中文字符
    pub fn contains_chinese(text: &str) -> bool {
        text.chars().any(|c| {
            (c >= '\u{4E00}' && c <= '\u{9FFF}')  // CJK Unified Ideographs
            || (c >= '\u{3400}' && c <= '\u{4DBF}') // CJK Extension A
            || (c >= '\u{F900}' && c <= '\u{FAFF}') // CJK Compatibility Ideographs
        })
    }

    /// 批量翻译: 将多段文本用换行符连接一次翻译, 再拆分返回
    /// 如果拆分数量不匹配则回退到逐条翻译
    /// 翻译失败时返回原文, 不影响主流程
    pub async fn translate_batch(&self, texts: &[String], to_lang: &str) -> Vec<String> {
        if texts.is_empty() {
            return vec![];
        }

        // 用换行符连接, 翻译 API 通常保留换行符
        let combined = texts.join("\n");

        match self.translate(&combined, to_lang).await {
            Ok(translated) => {
                let parts: Vec<&str> = translated.split('\n').collect();
                if parts.len() == texts.len() {
                    parts.iter().map(|s| s.trim().to_string()).collect()
                } else {
                    // 换行符数量不匹配, 回退到逐条翻译
                    self.translate_individual(texts, to_lang).await
                }
            }
            Err(_) => {
                // 批量翻译失败, 尝试逐条翻译
                self.translate_individual(texts, to_lang).await
            }
        }
    }

    /// 逐条翻译 (并发)
    async fn translate_individual(&self, texts: &[String], to_lang: &str) -> Vec<String> {
        let futures: Vec<_> = texts
            .iter()
            .map(|text| async move {
                self.translate(text, to_lang)
                    .await
                    .unwrap_or_else(|_| text.clone())
            })
            .collect();

        futures::future::join_all(futures).await
    }
}

impl Default for TranslateClient {
    fn default() -> Self {
        Self::new()
    }
}
