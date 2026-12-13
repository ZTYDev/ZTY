//! HTTP Range 探测和请求构造。
//!
//! 移植自 oaoi 启动器。Range 探测用于判断地址能不能走分片下载。拒绝 Range 的服务器仍然可以
//! 降级为普通流式下载。
//!
//! 注意: 此模块仅提供探测响应解析逻辑, 实际 HTTP 请求由调用方发起 (避免与 ZTY 现有
//! 下载管理器的 reqwest Client 冲突)。

use reqwest::header::{HeaderMap, HeaderName, CONTENT_LENGTH, CONTENT_RANGE, ETAG, LAST_MODIFIED};
use reqwest::{Method, Response, StatusCode};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct RangeProbe {
    pub source_url: String,
    pub url: String,
    pub total: Option<u64>,
    pub accepts_range: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContentRange {
    pub start: Option<u64>,
    pub end: Option<u64>,
    pub total: Option<u64>,
}

/// 解析探测响应, 提取 total / accepts_range / etag / last_modified。
///
/// 调用方负责发起 HTTP 请求并传入 Response。此函数消费 Response。
pub fn parse_probe_response(source_url: &str, response: Response) -> Result<RangeProbe, String> {
    let status = response.status();
    let final_url = response.url().to_string();
    let headers = response.headers().clone();
    let etag = header_string(&headers, &ETAG);
    let last_modified = header_string(&headers, &LAST_MODIFIED);

    if status == StatusCode::PARTIAL_CONTENT {
        let total = headers
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range_total);
        return Ok(RangeProbe {
            source_url: source_url.to_string(),
            url: final_url,
            total,
            accepts_range: total.is_some(),
            etag,
            last_modified,
        });
    }

    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        let total = headers
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range_total);
        return Ok(RangeProbe {
            source_url: source_url.to_string(),
            url: final_url,
            total,
            accepts_range: total.is_some(),
            etag,
            last_modified,
        });
    }

    if status.is_success() {
        let total = headers
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        return Ok(RangeProbe {
            source_url: source_url.to_string(),
            url: final_url,
            total,
            accepts_range: false,
            etag,
            last_modified,
        });
    }

    Err(format!("http status {status}"))
}

/// 根据探测结果和期望大小, 解析最终下载总大小。
pub fn resolve_total(
    probed_total: Option<u64>,
    expected_size: Option<u64>,
) -> Result<Option<u64>, String> {
    match (probed_total, expected_size) {
        (Some(probed), Some(expected)) if probed != expected => Err(format!(
            "size mismatch before download: expected {expected}, source reports {probed}"
        )),
        (Some(probed), _) => Ok(Some(probed)),
        (None, Some(expected)) => Ok(Some(expected)),
        (None, None) => Ok(None),
    }
}

fn header_string(headers: &HeaderMap, name: &HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_string())
}

pub fn parse_content_range(value: &str) -> Option<ContentRange> {
    let value = value.trim();
    let (unit, rest) = value.split_once(' ')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }

    let (range, total) = rest.rsplit_once('/')?;
    let total = parse_content_range_total_value(total.trim())?;
    let range = range.trim();
    if range == "*" {
        return Some(ContentRange {
            start: None,
            end: None,
            total,
        });
    }

    let (start, end) = range.split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let end = end.trim().parse::<u64>().ok()?;
    if start > end {
        return None;
    }

    Some(ContentRange {
        start: Some(start),
        end: Some(end),
        total,
    })
}

fn parse_content_range_total(value: &str) -> Option<u64> {
    parse_content_range(value)?.total
}

fn parse_content_range_total_value(value: &str) -> Option<Option<u64>> {
    if value == "*" {
        Some(None)
    } else {
        value.parse::<u64>().ok().map(Some)
    }
}

/// 判断请求方法是否适合做 Range 探测 (仅 GET 方法)。
pub fn should_probe_range(method: &Method) -> bool {
    *method == Method::GET
}

/// 返回探测建议的 Range 字节范围。
pub fn probe_range(probe_bytes: u64) -> (u64, u64) {
    let probe_end = probe_bytes.max(1).saturating_sub(1);
    (0, probe_end)
}

/// 探测超时建议值 (秒), 用于调用方设置 reqwest timeout。
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
