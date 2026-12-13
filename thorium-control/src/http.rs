use crate::routes::{self, RequestCtx};
use crate::store::Store;
use crate::util::{extract_query_param, write_http};
use crate::ws::serve_ws_stream;
use anyhow::Result;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, BufReader};
use tokio::sync::{broadcast, Mutex};

#[derive(Default)]
struct RequestHeaders {
    content_length: usize,
    provided_key: Option<String>,
    sec_ws_key: Option<String>,
    header_org: Option<String>,
    header_account: Option<String>,
}

pub struct ParsedRequest {
    pub method: String,
    pub path: String,
    pub query_str: String,
    pub provided_key: Option<String>,
    pub sec_ws_key: Option<String>,
    pub header_org: Option<String>,
    pub header_account: Option<String>,
    pub body: Vec<u8>,
}

fn apply_header(headers: &mut RequestHeaders, line: &str) {
    let Some((k, v)) = line.split_once(':') else {
        return;
    };
    let val = v.trim();
    match k.to_ascii_lowercase().as_str() {
        "content-length" => headers.content_length = val.parse().unwrap_or(0),
        "x-api-key" => headers.provided_key = Some(val.to_string()),
        "authorization" => {
            if let Some(tok) = val.strip_prefix("Bearer ") {
                headers.provided_key = Some(tok.trim().to_string());
            }
        }
        "sec-websocket-key" => headers.sec_ws_key = Some(val.to_string()),
        "x-thorium-org" => headers.header_org = Some(val.to_string()),
        "x-thorium-account" => headers.header_account = Some(val.to_string()),
        _ => {}
    }
}

async fn read_request<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> Result<Option<ParsedRequest>> {
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).await? == 0 {
        return Ok(None);
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(None);
    }
    let method = parts[0].to_string();
    let (path, query_str) = parts[1]
        .split_once('?')
        .map(|(p, q)| (p.to_string(), q.to_string()))
        .unwrap_or_else(|| (parts[1].to_string(), String::new()));

    let mut headers = RequestHeaders::default();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        apply_header(&mut headers, trimmed);
    }

    let mut body = vec![0u8; headers.content_length];
    if headers.content_length > 0 {
        reader.read_exact(&mut body).await?;
    }

    Ok(Some(ParsedRequest {
        method,
        path,
        query_str,
        provided_key: headers.provided_key,
        sec_ws_key: headers.sec_ws_key,
        header_org: headers.header_org,
        header_account: headers.header_account,
        body,
    }))
}

fn is_authorized(api_key: Option<&str>, path: &str, provided: Option<&str>) -> bool {
    match api_key {
        None => true,
        Some(_) if path == "/api/v1/health" => true,
        Some(expected) => provided == Some(expected),
    }
}

pub struct HttpRuntime {
    pub store: Arc<Mutex<Store>>,
    pub api_key: Arc<Option<String>>,
    pub webhook_url: Arc<Option<String>>,
    pub ml_scorer_url: Arc<Option<String>>,
    pub federation_peers: Arc<Vec<String>>,
    pub ws_tx: broadcast::Sender<String>,
}

pub async fn handle_connection<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    rt: Arc<HttpRuntime>,
) -> Result<()> {
    let (reader_half, mut writer) = tokio::io::split(stream);
    let mut reader = BufReader::new(reader_half);

    let Some(req) = read_request(&mut reader).await? else {
        return Ok(());
    };

    if req.method == "OPTIONS" {
        return write_http(&mut writer, 204, "").await;
    }

    if !is_authorized(rt.api_key.as_deref(), &req.path, req.provided_key.as_deref()) {
        return write_http(&mut writer, 401, r#"{"error":"unauthorized"}"#).await;
    }

    if req.method == "GET" && req.path == "/api/v1/ws/telemetry" {
        if let Some(key) = req.sec_ws_key.as_deref() {
            return serve_ws_stream(&mut writer, key, &req.query_str, &rt.store, &rt.ws_tx).await;
        }
    }

    let eff_org = req
        .header_org
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| extract_query_param(&req.query_str, "org_id"));
    let eff_acct = req
        .header_account
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| extract_query_param(&req.query_str, "account"));

    let ctx = RequestCtx {
        method: &req.method,
        path: &req.path,
        query_str: &req.query_str,
        org_id: &eff_org,
        account: &eff_acct,
        body: &req.body,
        store: &rt.store,
        webhook_url: &rt.webhook_url,
        ml_scorer_url: &rt.ml_scorer_url,
        federation_peers: &rt.federation_peers,
        ws_tx: &rt.ws_tx,
    };
    let (status, json_body) = routes::dispatch(&ctx).await;
    write_http(&mut writer, status, &json_body).await
}
