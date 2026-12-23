//! 视觉评审接口。
//!
//! 视觉评审与几何检测状态**分开记录**：几何检测由本 crate 本地确定性执行；
//! 视觉评审通过 [`VisualReviewer`] 接入外部视觉服务。未配置服务时返回
//! `status = "not_executed"` 并给出 `reason`，不会伪造问题或通过结论。

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::camera::RenderOutput;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualReviewRequest {
    pub action: String,
    pub frame_index: Option<u32>,
    pub views: Vec<RenderOutput>,
    pub worst_frame_png: Option<String>,
    pub object_ids: Vec<String>,
    pub prompt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualIssue {
    pub id: String,
    /// 问题所属对象 ID（视觉模型只能从请求给出的候选对象中挑选）。
    pub object_id: Option<String>,
    /// 机位 / 视角名（front/back/side/worst_frame）。
    pub view: String,
    pub frame_index: Option<u32>,
    /// 问题位置的文字描述（例如“腰部右侧衣摆”）。
    pub location: String,
    /// 归一化图像区域 [min_x, min_y, max_x, max_y]，坐标 0..1。
    pub region: [f32; 4],
    pub severity: String,
    pub description: String,
    /// 修改建议。
    pub suggestion: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VisualReviewStatus {
    Executed,
    NotExecuted,
}

impl VisualReviewStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            VisualReviewStatus::Executed => "executed",
            VisualReviewStatus::NotExecuted => "not_executed",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualReviewReport {
    pub status: VisualReviewStatus,
    pub executed: bool,
    pub provider: String,
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub reviewed_images: usize,
    pub issues: Vec<VisualIssue>,
}

pub trait VisualReviewer {
    fn provider(&self) -> String;
    fn review(&self, request: &VisualReviewRequest) -> VisualReviewReport;
}

/// 默认：未配置视觉服务。明确记录 `status=not_executed` 与原因。
#[derive(Debug, Clone)]
pub struct UnconfiguredVisualReviewer {
    pub provider: String,
    pub reason: String,
}

impl UnconfiguredVisualReviewer {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            provider: "unconfigured".into(),
            reason: reason.into(),
        }
    }
    /// 从环境变量构造：`STUDIO_VISUAL_REVIEW_ENDPOINT` 未设置 / 离线构建均不执行。
    pub fn from_env() -> Self {
        match std::env::var("STUDIO_VISUAL_REVIEW_ENDPOINT") {
            Err(_) => Self::new("未配置视觉评审服务：环境变量 STUDIO_VISUAL_REVIEW_ENDPOINT 未设置；视觉评审未执行，仅记录几何检测结果"),
            Ok(ep) if ep.trim().is_empty() => Self::new("未配置视觉评审服务：STUDIO_VISUAL_REVIEW_ENDPOINT 为空；视觉评审未执行"),
            Ok(ep) => Self::new(format!("视觉评审服务端点 {ep} 已配置，但当前离线构建未接入该外部服务调用；视觉评审未执行，仅记录几何检测结果")),
        }
    }
}

impl VisualReviewer for UnconfiguredVisualReviewer {
    fn provider(&self) -> String {
        self.provider.clone()
    }
    fn review(&self, request: &VisualReviewRequest) -> VisualReviewReport {
        VisualReviewReport {
            status: VisualReviewStatus::NotExecuted,
            executed: false,
            provider: self.provider.clone(),
            reason: Some(self.reason.clone()),
            error: None,
            reviewed_images: request.views.len() + usize::from(request.worst_frame_png.is_some()),
            issues: Vec::new(),
        }
    }
}

/// 静态/模拟视觉评审器（用于测试协议与合并逻辑；也可作为离线人工/脚本输入载体）。
#[derive(Debug, Clone)]
pub struct StaticVisualReviewer {
    pub provider: String,
    pub issues: Vec<VisualIssue>,
}

impl StaticVisualReviewer {
    pub fn new(issues: Vec<VisualIssue>) -> Self {
        Self {
            provider: "static".into(),
            issues,
        }
    }
}

impl VisualReviewer for StaticVisualReviewer {
    fn provider(&self) -> String {
        self.provider.clone()
    }
    fn review(&self, request: &VisualReviewRequest) -> VisualReviewReport {
        // 只保留属于请求中候选对象的对象 ID，避免模型幻觉出不存在的对象。
        let known: std::collections::BTreeSet<&str> =
            request.object_ids.iter().map(|s| s.as_str()).collect();
        let issues = self
            .issues
            .iter()
            .filter(|i| i.object_id.as_deref().map_or(true, |id| known.contains(id)))
            .cloned()
            .collect::<Vec<_>>();
        let status = if request.views.is_empty() && request.worst_frame_png.is_none() {
            VisualReviewStatus::NotExecuted
        } else {
            VisualReviewStatus::Executed
        };
        VisualReviewReport {
            status,
            executed: status == VisualReviewStatus::Executed,
            provider: self.provider.clone(),
            reason: (status == VisualReviewStatus::NotExecuted)
                .then(|| "没有可评审的渲染图".to_string()),
            error: None,
            reviewed_images: request.views.len() + usize::from(request.worst_frame_png.is_some()),
            issues,
        }
    }
}

/// 配置是否就绪：仅检查环境变量，不泄露端点中的 key/query。
pub fn visual_endpoint_configured() -> bool {
    std::env::var("STUDIO_VISUAL_REVIEW_ENDPOINT")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

/// 可注入的 HTTP JSON 视觉评审客户端。
///
/// 请求：`POST <endpoint>`，JSON 包含 action/frame/object_ids/prompt 与每个渲染视图的 PNG base64。
/// 响应：`{"issues":[VisualIssue, ...]}`。任何网络错误、超时、非 2xx、畸形 JSON、非法字段
/// 都 fail-closed 为 `status=not_executed`，绝不返回 `executed=true`。
#[derive(Debug, Clone)]
pub struct HttpVisualReviewer {
    pub endpoint: String,
    pub api_key: Option<String>,
    pub model: Option<String>,
    pub timeout: Duration,
}

impl HttpVisualReviewer {
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            api_key: std::env::var("STUDIO_VISUAL_REVIEW_API_KEY")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            model: std::env::var("STUDIO_VISUAL_REVIEW_MODEL")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            timeout: Duration::from_millis(
                std::env::var("STUDIO_VISUAL_REVIEW_TIMEOUT_MS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(5000),
            ),
        }
    }

    pub fn from_env() -> Option<Self> {
        let ep = std::env::var("STUDIO_VISUAL_REVIEW_ENDPOINT").ok()?;
        let ep = ep.trim().to_string();
        if ep.is_empty() {
            None
        } else {
            Some(Self::new(ep))
        }
    }

    fn fail(&self, reason: String, error: String, images: usize) -> VisualReviewReport {
        VisualReviewReport {
            status: VisualReviewStatus::NotExecuted,
            executed: false,
            provider: "http-json".into(),
            reason: Some(reason),
            error: Some(error),
            reviewed_images: images,
            issues: Vec::new(),
        }
    }

    fn images(&self, request: &VisualReviewRequest) -> Result<usize, String> {
        let mut count = request.views.len();
        for v in &request.views {
            std::fs::read(&v.path).map_err(|e| format!("读取渲染图失败 {}: {e}", v.path))?;
        }
        if let Some(p) = &request.worst_frame_png {
            std::fs::read(p).map_err(|e| format!("读取最差帧失败 {p}: {e}"))?;
            count += 1;
        }
        Ok(count)
    }

    fn build_body(&self, request: &VisualReviewRequest) -> Result<String, String> {
        let views = request.views.iter().map(|v| {
            let bytes = std::fs::read(&v.path).map_err(|e| format!("读取渲染图失败 {}: {e}", v.path))?;
            Ok(serde_json::json!({
                "view": v.view, "path": v.path, "width": v.width, "height": v.height,
                "sha256": v.sha256, "triangles_total": v.triangles_total, "triangles_drawn": v.triangles_drawn,
                "pixels_covered": v.pixels_covered, "image_base64": base64_encode(&bytes),
            }))
        }).collect::<Result<Vec<_>, String>>()?;
        let worst = match &request.worst_frame_png {
            Some(p) => {
                let bytes = std::fs::read(p).map_err(|e| format!("读取最差帧失败 {p}: {e}"))?;
                Some(serde_json::json!({"path": p, "image_base64": base64_encode(&bytes)}))
            }
            None => None,
        };
        let body = serde_json::json!({
            "action": request.action,
            "frame_index": request.frame_index,
            "object_ids": request.object_ids,
            "prompt": request.prompt,
            "model": self.model,
            "views": views,
            "worst_frame_png": worst,
        });
        serde_json::to_string(&body).map_err(|e| format!("构造视觉评审请求失败: {e}"))
    }

    fn post(&self, body: &str) -> Result<serde_json::Value, String> {
        if self.endpoint.starts_with("https://") {
            return Err("HTTPS 端点当前未实现 TLS 客户端（fail-closed）；请使用本地 http:// 网关或升级传输层".into());
        }
        let url = self
            .endpoint
            .strip_prefix("http://")
            .ok_or_else(|| "端点必须以 http:// 开头（不支持或未实现的协议）".to_string())?;
        let (authority, path) = match url.split_once('/') {
            Some((a, p)) => (a, format!("/{p}")),
            None => (url, "/".to_string()),
        };
        let hostport = authority.rsplit('@').next().unwrap_or(authority);
        let addr_str = if hostport.contains(':') {
            hostport.to_string()
        } else {
            format!("{hostport}:80")
        };
        let addrs: Vec<_> = addr_str
            .to_socket_addrs()
            .map_err(|e| format!("解析视觉评审端点失败: {e}"))?
            .collect();
        let mut last_err = None;
        let mut stream = None;
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, self.timeout) {
                Ok(s) => {
                    stream = Some(s);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        let mut stream = stream.ok_or_else(|| {
            format!(
                "连接视觉评审服务失败: {}",
                last_err
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "无地址".into())
            )
        })?;
        stream.set_read_timeout(Some(self.timeout)).ok();
        stream.set_write_timeout(Some(self.timeout)).ok();
        let mut req = format!(
            "POST {path} HTTP/1.1\r\nHost: {hostport}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(key) = &self.api_key {
            req.push_str(&format!("Authorization: Bearer {key}\r\n"));
        }
        if let Some(model) = &self.model {
            req.push_str(&format!("X-Visual-Model: {model}\r\n"));
        }
        req.push_str("\r\n");
        req.push_str(body);
        stream
            .write_all(req.as_bytes())
            .map_err(|e| format!("发送视觉评审请求失败: {e}"))?;
        stream.flush().ok();
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .map_err(|e| format!("读取视觉评审响应失败: {e}"))?;
        if raw.len() > 8 * 1024 * 1024 {
            return Err("视觉评审响应超过 8MiB 上限".into());
        }
        let text = String::from_utf8(raw).map_err(|e| format!("视觉评审响应不是 UTF-8: {e}"))?;
        let (head, body_part) = text
            .split_once("\r\n\r\n")
            .ok_or_else(|| "视觉评审 HTTP 响应格式非法".to_string())?;
        let mut lines = head.lines();
        let status_line = lines
            .next()
            .ok_or_else(|| "视觉评审 HTTP 响应缺少状态行".to_string())?;
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| "视觉评审 HTTP 状态行非法".to_string())?;
        if !(200..300).contains(&status) {
            return Err(format!("视觉评审服务返回 HTTP {status}"));
        }
        let mut content_length = None;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    content_length = v.trim().parse::<usize>().ok();
                }
                if k.eq_ignore_ascii_case("transfer-encoding")
                    && v.to_ascii_lowercase().contains("chunked")
                {
                    return Err(
                        "视觉评审响应使用 chunked 编码，当前客户端不支持（fail-closed）".into(),
                    );
                }
            }
        }
        let body_text = if let Some(len) = content_length {
            if body_part.len() < len {
                return Err(format!(
                    "视觉评审响应正文截断: {} < {}",
                    body_part.len(),
                    len
                ));
            }
            &body_part[..len]
        } else {
            body_part
        };
        serde_json::from_str::<serde_json::Value>(body_text)
            .map_err(|e| format!("视觉评审响应 JSON 非法: {e}"))
    }
}

impl VisualReviewer for HttpVisualReviewer {
    fn provider(&self) -> String {
        "http-json".to_string()
    }
    fn review(&self, request: &VisualReviewRequest) -> VisualReviewReport {
        let images = self.images(request).unwrap_or(request.views.len());
        if request.views.is_empty() && request.worst_frame_png.is_none() {
            return self.fail("没有可评审的渲染图".into(), "empty_images".into(), images);
        }
        let body = match self.build_body(request) {
            Ok(b) => b,
            Err(e) => return self.fail(format!("视觉评审未执行：{e}"), e, images),
        };
        let resp = match self.post(&body) {
            Ok(v) => v,
            Err(e) => return self.fail(format!("视觉评审未执行：{e}"), e, images),
        };
        let issues_value = match resp.get("issues") {
            Some(v) if v.is_array() => v,
            _ => {
                return self.fail(
                    "视觉评审未执行：响应缺少 issues 数组".into(),
                    "malformed_response: missing issues".into(),
                    images,
                )
            }
        };
        let parsed: Result<Vec<VisualIssue>, _> = serde_json::from_value(issues_value.clone());
        let mut issues = match parsed {
            Ok(v) => v,
            Err(e) => {
                return self.fail(
                    format!("视觉评审未执行：issues 字段不合法: {e}"),
                    format!("malformed_response: {e}"),
                    images,
                )
            }
        };
        for i in &issues {
            if i.id.trim().is_empty()
                || i.location.trim().is_empty()
                || i.suggestion.trim().is_empty()
                || i.description.trim().is_empty()
            {
                return self.fail(
                    "视觉评审未执行：issue 缺少 id/location/description/suggestion".into(),
                    "malformed_response: empty required field".into(),
                    images,
                );
            }
            if !["low", "medium", "high", "critical"].contains(&i.severity.as_str()) {
                return self.fail(
                    format!("视觉评审未执行：未知严重级别 {}", i.severity),
                    "malformed_response: invalid severity".into(),
                    images,
                );
            }
            if i.region
                .iter()
                .any(|v| !v.is_finite() || *v < 0.0 || *v > 1.0)
                || i.region[0] > i.region[2]
                || i.region[1] > i.region[3]
            {
                return self.fail(
                    "视觉评审未执行：region 超出 0..1 或边界顺序非法".into(),
                    "malformed_response: invalid region".into(),
                    images,
                );
            }
        }
        let known: std::collections::BTreeSet<&str> =
            request.object_ids.iter().map(|s| s.as_str()).collect();
        issues.retain(|i| i.object_id.as_deref().map_or(true, |id| known.contains(id)));
        VisualReviewReport {
            status: VisualReviewStatus::Executed,
            executed: true,
            provider: "http-json".into(),
            reason: None,
            error: None,
            reviewed_images: images,
            issues,
        }
    }
}

/// 根据环境变量选择视觉评审器：配置了 HTTP 端点则走真实 HTTP 客户端，否则明确 Unconfigured。
pub fn visual_reviewer_from_env() -> Box<dyn VisualReviewer> {
    match HttpVisualReviewer::from_env() {
        Some(r) => Box::new(r),
        None => Box::new(UnconfiguredVisualReviewer::from_env()),
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req() -> VisualReviewRequest {
        VisualReviewRequest {
            action: "walk".into(),
            frame_index: Some(2),
            views: vec![RenderOutput {
                view: "front".into(),
                path: "/tmp/front.png".into(),
                width: 16,
                height: 16,
                sha256: "x".into(),
                triangles_total: 1,
                triangles_drawn: 1,
                pixels_covered: 1,
            }],
            worst_frame_png: None,
            object_ids: vec!["obj:cloak".into()],
            prompt: None,
        }
    }

    #[test]
    fn unconfigured_records_not_executed_with_reason() {
        let r = UnconfiguredVisualReviewer::new("no service").review(&req());
        assert_eq!(r.status, VisualReviewStatus::NotExecuted);
        assert!(!r.executed);
        assert_eq!(r.reason.as_deref(), Some("no service"));
        assert!(r.issues.is_empty());
        let j = serde_json::to_value(&r).unwrap();
        assert_eq!(j["status"], "not_executed");
    }

    #[test]
    fn static_reviewer_filters_unknown_objects_and_reports_issue_location() {
        let v = StaticVisualReviewer::new(vec![
            VisualIssue {
                id: "v1".into(),
                object_id: Some("obj:cloak".into()),
                view: "front".into(),
                frame_index: Some(2),
                location: "腰部右侧衣摆".into(),
                region: [0.4, 0.5, 0.6, 0.8],
                severity: "medium".into(),
                description: "穿透".into(),
                suggestion: "增大该处碰撞偏移 0.02".into(),
            },
            VisualIssue {
                id: "v2".into(),
                object_id: Some("obj:ghost".into()),
                view: "front".into(),
                frame_index: None,
                location: "x".into(),
                region: [0.0, 0.0, 1.0, 1.0],
                severity: "low".into(),
                description: "d".into(),
                suggestion: "s".into(),
            },
        ]);
        let r = v.review(&req());
        assert_eq!(r.status, VisualReviewStatus::Executed);
        assert_eq!(r.issues.len(), 1);
        assert_eq!(r.issues[0].object_id.as_deref(), Some("obj:cloak"));
        assert!(r.issues[0].suggestion.contains("偏移"));
    }

    fn req_with_png(path: &str) -> VisualReviewRequest {
        VisualReviewRequest {
            action: "walk".into(),
            frame_index: Some(2),
            views: vec![RenderOutput {
                view: "front".into(),
                path: path.into(),
                width: 2,
                height: 2,
                sha256: "x".into(),
                triangles_total: 1,
                triangles_drawn: 1,
                pixels_covered: 1,
            }],
            worst_frame_png: None,
            object_ids: vec!["obj:cloak".into()],
            prompt: Some("检查穿透".into()),
        }
    }

    struct MockServer {
        addr: String,
        handle: Option<std::thread::JoinHandle<()>>,
    }
    impl MockServer {
        fn start(
            status: &'static str,
            body: &'static str,
            delay_ms: u64,
            seen_tx: std::sync::mpsc::Sender<String>,
        ) -> Self {
            use std::net::TcpListener;
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap().to_string();
            let handle = std::thread::spawn(move || {
                if let Ok((mut s, _)) = listener.accept() {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 4096];
                    s.set_read_timeout(Some(Duration::from_millis(500))).ok();
                    loop {
                        match s.read(&mut tmp) {
                            Ok(0) => break,
                            Ok(n) => {
                                buf.extend_from_slice(&tmp[..n]);
                                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                    let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                                    let cl = head
                                        .lines()
                                        .find_map(|l| {
                                            l.split_once(':')
                                                .filter(|(k, _)| {
                                                    k.eq_ignore_ascii_case("content-length")
                                                })
                                                .and_then(|(_, v)| v.trim().parse::<usize>().ok())
                                        })
                                        .unwrap_or(0);
                                    if buf.len() >= pos + 4 + cl {
                                        break;
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    let _ = seen_tx.send(String::from_utf8_lossy(&buf).to_string());
                    if delay_ms > 0 {
                        std::thread::sleep(Duration::from_millis(delay_ms));
                    }
                    let resp = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
                    let _ = s.write_all(resp.as_bytes());
                }
            });
            Self {
                addr,
                handle: Some(handle),
            }
        }
    }
    impl Drop for MockServer {
        fn drop(&mut self) {
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    fn temp_png(tag: &str) -> String {
        let p = std::env::temp_dir().join(format!(
            "studio-visual-{tag}-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&p, b"\x89PNG\r\n\x1a\nfake").unwrap();
        p.to_string_lossy().to_string()
    }

    #[test]
    fn http_reviewer_pass_and_issues_and_unknown_object_filter() {
        let png = temp_png("ok");
        let body = r#"{"issues":[{"id":"i1","object_id":"obj:cloak","view":"front","frame_index":2,"location":"腰部","region":[0.1,0.2,0.4,0.5],"severity":"high","description":"穿透","suggestion":"增大偏移"}]}"#;
        let (tx, rx) = std::sync::mpsc::channel();
        let srv = MockServer::start("200 OK", body, 0, tx);
        let r = HttpVisualReviewer::new(format!("http://{}/review", srv.addr))
            .review(&req_with_png(&png));
        assert_eq!(r.status, VisualReviewStatus::Executed);
        assert!(r.executed);
        assert_eq!(r.issues.len(), 1);
        assert_eq!(r.issues[0].object_id.as_deref(), Some("obj:cloak"));
        let seen = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(seen.contains("POST /review HTTP/1.1"));
        assert!(seen.contains("\"image_base64\""));
        drop(srv);
        let _ = std::fs::remove_file(&png);

        let png2 = temp_png("ok2");
        let body2 = r#"{"issues":[]}"#;
        let (tx2, _rx2) = std::sync::mpsc::channel();
        let srv2 = MockServer::start("200 OK", body2, 0, tx2);
        let r2 = HttpVisualReviewer::new(format!("http://{}/review", srv2.addr))
            .review(&req_with_png(&png2));
        assert_eq!(r2.status, VisualReviewStatus::Executed);
        assert!(r2.issues.is_empty());
        drop(srv2);
        let _ = std::fs::remove_file(&png2);
    }

    #[test]
    fn http_reviewer_fail_closed_on_500_timeout_malformed_and_bad_fields() {
        let png = temp_png("fail");
        let cases: [(&'static str, &'static str, u64); 4] = [
            ("500 Internal Server Error", "{}", 0),
            ("200 OK", "not-json", 0),
            ("200 OK", r#"{"wrong":[]}"#, 0),
            (
                "200 OK",
                r#"{"issues":[{"id":"i","view":"front","location":"x","region":[0,0,1,1],"severity":"bogus","description":"d","suggestion":"s"}]}"#,
                0,
            ),
        ];
        for (status, body, delay) in cases {
            let (tx, _rx) = std::sync::mpsc::channel();
            let srv = MockServer::start(status, body, delay, tx);
            let r = HttpVisualReviewer::new(format!("http://{}/review", srv.addr))
                .review(&req_with_png(&png));
            assert_eq!(
                r.status,
                VisualReviewStatus::NotExecuted,
                "case {status} {body}"
            );
            assert!(!r.executed);
            assert!(r.error.is_some());
        }
        // 超时：服务延迟 300ms，客户端 50ms 超时
        let (tx, _rx) = std::sync::mpsc::channel();
        let srv = MockServer::start("200 OK", r#"{"issues":[]}"#, 300, tx);
        let mut slow = HttpVisualReviewer::new(format!("http://{}/review", srv.addr));
        slow.timeout = Duration::from_millis(50);
        let r = slow.review(&req_with_png(&png));
        assert_eq!(r.status, VisualReviewStatus::NotExecuted);
        assert!(
            r.error.as_ref().unwrap().contains("读取")
                || r.reason.as_ref().unwrap().contains("未执行")
        );
        drop(srv);
        let _ = std::fs::remove_file(&png);
    }

    #[test]
    fn base64_encoding_matches_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }
}
