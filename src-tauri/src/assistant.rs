//! This transport can only send chat requests. It has no access to the ledger,
//! file system tools or model-selected destinations.
use reqwest::{blocking::Client, redirect::Policy};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{io::Read, time::Duration};
use tauri::AppHandle;

const ENDPOINT: &str = "https://api.deepseek.com/chat/completions";
const RESPONSE_LIMIT: u64 = 512 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    model: String,
    messages: Vec<Value>,
    #[serde(default)]
    tools: Vec<Value>,
    #[serde(default)]
    images: Vec<String>,
    approved_images: Option<usize>,
}

fn request_body(mut input: Request) -> Result<Value, String> {
    if input.model.is_empty()
        || input.model.len() > 96
        || !input
            .model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c))
    {
        return Err("模型名无效，请核对 DeepSeek 设置".into());
    }
    if input.messages.is_empty()
        || input.messages.len() > 48
        || input.tools.len() > 36
        || input.messages.iter().any(|m| {
            !(m["content"].is_string()
                || (m["role"] == "assistant"
                    && m["tool_calls"].is_array()
                    && m["content"].is_null()))
        })
        || json!([input.messages, input.tools]).to_string().len() > 256 * 1024
    {
        return Err("本次对话过长或格式无效，请缩小查询范围".into());
    }
    if !input.images.is_empty() {
        let Some(user) = input.messages.last_mut().filter(|m| m["role"] == "user") else {
            return Err("缺少图片分析说明".into());
        };
        if !input.tools.is_empty()
            || input.approved_images != Some(input.images.len())
            || input.images.len() > 4
            || input.images.iter().map(String::len).sum::<usize>() > 8 * 1024 * 1024
        {
            return Err("图片需逐次授权，单次最多 4 张，请重新选择".into());
        }
        let mut content = vec![json!({"type":"text","text":user["content"]})];
        for image in input.images {
            let encoded = image
                .strip_prefix("data:image/jpeg;base64,")
                .ok_or("只接受本次处理的 JPEG 副本")?;
            if !encoded.starts_with("/9j/")
                || !encoded
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"+/=".contains(&c))
            {
                return Err("图片格式不正确，请重新选择".into());
            }
            content.push(json!({"type":"image_url","image_url":{"url":image}}));
        }
        user["content"] = Value::Array(content);
    }
    let mut body = json!({
        "model":input.model, "messages":input.messages, "stream":false,
        "max_tokens":2048, "thinking":{"type":"disabled"}
    });
    if !input.tools.is_empty() {
        body["tools"] = Value::Array(input.tools);
    }
    Ok(body)
}

fn completion(data: &[u8]) -> Result<Value, String> {
    if data.len() as u64 > RESPONSE_LIMIT {
        return Err("模型输出过长，请分成几次处理".into());
    }
    let result: Value = serde_json::from_slice(data).map_err(|_| "模型响应格式有误，请稍后重试")?;
    let choice = &result["choices"][0];
    if !matches!(
        choice["finish_reason"].as_str(),
        Some("stop" | "tool_calls")
    ) {
        return Err("模型未完整回答，未提交更改。请简化问题后重试".into());
    }
    let message = &choice["message"];
    if message["role"] != "assistant"
        || (!message["content"].is_string() && !message["tool_calls"].is_array())
    {
        return Err("模型响应中缺少答案".into());
    }
    // Do not forward provider debugging data, reasoning traces or raw errors.
    Ok(
        json!({"content":message["content"],"tool_calls":message["tool_calls"],
              "tokens":result["usage"]["total_tokens"].as_u64()}),
    )
}

fn send(body: &Value, key: &str) -> Result<Value, String> {
    if key.trim().is_empty() {
        return Err("请先在助手设置中保存 DeepSeek API 密钥".into());
    }
    let client = Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(50))
        .build()
        .map_err(|_| "无法建立安全连接")?;
    let response = client
        .post(ENDPOINT)
        .bearer_auth(key)
        .json(body)
        .send()
        .map_err(|_| "DeepSeek 连接失败或超时，检查网络后重试。不会自动重传图片")?;
    if !response.status().is_success() {
        return Err(match response.status().as_u16() {
            401 | 403 => "DeepSeek 拒绝访问，请检查密钥及模型权限",
            402 => "DeepSeek 余额不足，请检查账号",
            400 | 404 | 422 => "DeepSeek 不接受本次请求，请检查模型名、识图和工具调用支持",
            429 => "请求过于频繁，请稍后重试",
            _ => "DeepSeek 服务暂时不可用，请稍后重试",
        }
        .into());
    }
    let mut data = Vec::new();
    response
        .take(RESPONSE_LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|_| "模型响应中断")?;
    completion(&data)
}

#[tauri::command]
pub async fn assistant_model(app: AppHandle, payload: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let input: Request = serde_json::from_value(payload).map_err(|_| "模型参数格式错误")?;
        let body = request_body(input)?;
        let key = crate::secrets::get(&app, "deepseek")?.ok_or("请先保存 DeepSeek API 密钥")?;
        send(&body, &key)
    })
    .await
    .map_err(|_| "助手任务已终止")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn images_require_a_separate_approved_turn() {
        let request = |value| request_body(serde_json::from_value(value).unwrap());
        let mut input = json!({"model":"deepseek-flash","messages":[{"role":"user","content":"营养标签"}],
                               "images":["data:image/jpeg;base64,/9j/AAAA"]});
        assert!(request(input.clone()).is_err());
        input["approvedImages"] = json!(1);
        let result = request(input.clone()).unwrap();
        assert_eq!(
            result["messages"][0]["content"][1]["image_url"]["url"],
            input["images"][0]
        );
        assert!(result["tools"].is_null());
        input["tools"] = json!([{}]);
        assert!(request(input.clone()).is_err());
        input["tools"] = json!([]);
        input["images"][0] = json!("https://example.org/foo.jpg");
        assert!(request(input.clone()).is_err());
        input["messages"][0]["content"] = json!([{"type":"image_url"}]);
        input["images"] = json!([]);
        assert!(request(input).is_err());
    }
    #[test]
    fn rejects_truncation_and_omits_provider_details() {
        let mut data = json!({"choices":[{"finish_reason":"length","message":{
        "role":"assistant","content":"x","reasoning_content":"private"
        }}],"usage":{"total_tokens":50}});
        assert!(completion(data.to_string().as_bytes()).is_err());
        data["choices"][0]["finish_reason"] = json!("stop");
        let reply = completion(data.to_string().as_bytes()).unwrap();
        assert_eq!(reply["tokens"], 50);
        assert!(!reply.to_string().contains("private"));
    }
}
