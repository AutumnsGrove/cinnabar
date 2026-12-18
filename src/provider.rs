//! The model provider: OpenCode Go's OpenAI-compatible Chat Completions endpoint, with
//! DeepSeek V4.1 Flash as the default model (K7, K48).
//!
//! The provider is a `Painter`: it sends the prompt built by the loop, the tool schemas, and any
//! pictures `look` wrote on the previous step, and turns the reply into tool calls and a `Usage`
//! record. Cost is recorded, never inferred after the fact: every field the API reports
//! (`cost`, `opencode.list_cost`, `opencode.allowance`) is kept, plus our own estimate from the
//! published DeepSeek V4.1 Flash rate card so there is still a number if one is missing.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::painter::{Painter, RawCall, Reply, Turn, Usage};
use crate::tools;

/// The environment variable that holds the OpenCode Go API key. The same name is used in
/// `~/Cinnabar/.env` (mode 0600, placed by Autumn) and in the container's environment.
pub const KEY_VAR: &str = "OPENCODE_GO_API_KEY";

/// The Go endpoint for DeepSeek V4.1 Flash, from the OpenCode Console's model list.
pub const DEFAULT_BASE_URL: &str = "https://opencode.ai/inference/go/openai/v1";

/// DeepSeek V4.1 Flash on Go.
pub const DEFAULT_MODEL: &str = "deepseek-v4.1-flash";

/// How long one model request may take before it is treated as a failed sitting. A sitting that
/// hangs on the network faster than the watchdog should fail itself with a sentence.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(600);

/// How many times a request is retried after a gateway/rate-limit error, with a doubling wait.
const REQUEST_RETRIES: u32 = 4;

/// Gateway states that mean "try again shortly" rather than "this request is wrong". They are
/// returned before the model runs, so a retry does not spend tokens twice.
fn retryable_status(status: u16) -> bool {
    matches!(status, 429 | 500 | 502 | 503 | 504)
}

fn retry_delay(attempt: u32) -> Duration {
    Duration::from_secs(2u64.pow(attempt.min(4)))
}

/// Where the key lives when it is not already in the process environment.
pub fn default_env_file() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Cinnabar").join(".env"))
}

/// Read the API key without ever printing or logging it. The process environment wins, then the
/// env file (default `~/Cinnabar/.env`, which must not be readable by group or other).
pub fn load_key(env_file: Option<&Path>) -> Result<String> {
    if let Ok(key) = std::env::var(KEY_VAR) {
        let key = key.trim().to_string();
        if !key.is_empty() {
            return Ok(key);
        }
    }
    let Some(path) = env_file.map(Path::to_path_buf).or_else(default_env_file) else {
        return Err(Error::Provider(format!(
            "no {KEY_VAR} is set and there is no home directory to find ~/Cinnabar/.env in"
        )));
    };
    let text = std::fs::read_to_string(&path).map_err(|e| {
        Error::Provider(format!(
            "no {KEY_VAR} is set and the key file {} could not be read ({e}); put {KEY_VAR}=... in it at mode 0600",
            path.display()
        ))
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path)
            .map_err(|e| Error::io(format!("cannot stat {}", path.display()), e))?
            .permissions()
            .mode()
            & 0o777;
        if mode & 0o077 != 0 {
            return Err(Error::Provider(format!(
                "the key file {} is mode {:04o}; it must be 0600 so only its owner can read it",
                path.display(),
                mode
            )));
        }
    }
    let key = parse_env_key(&text).ok_or_else(|| {
        Error::Provider(format!(
            "the key file {} has no {KEY_VAR}=... line",
            path.display()
        ))
    })?;
    if key.is_empty() {
        return Err(Error::Provider(format!(
            "the key file {} has an empty {KEY_VAR}",
            path.display()
        )));
    }
    Ok(key)
}

/// Pull one `KEY=value` line out of an env file, ignoring comments, blank lines and optional
/// surrounding quotes. The value is never printed by anything that calls this.
fn parse_env_key(text: &str) -> Option<String> {
    let mut found = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if name.trim() != KEY_VAR {
            continue;
        }
        let mut value = value.trim().to_string();
        if value.len() >= 2
            && ((value.starts_with('"') && value.ends_with('"'))
                || (value.starts_with('\'') && value.ends_with('\'')))
        {
            value = value[1..value.len() - 1].to_string();
        }
        found = Some(value);
    }
    found
}

pub struct OpenCodeGo {
    runtime: tokio::runtime::Runtime,
    client: reqwest::Client,
    base_url: String,
    model: String,
    key: String,
    /// One stable id per sitting, sent as `x-opencode-session` so Go can route and cache the
    /// conversation. Without it Go answers 400 MissingSessionID.
    session: String,
}

impl OpenCodeGo {
    /// Build the provider. `base_url` is the API root (`.../v1`) and `model` is the model id.
    pub fn new(
        model: impl Into<String>,
        base_url: impl Into<String>,
        key: impl Into<String>,
    ) -> Result<Self> {
        let key = key.into();
        if key.trim().is_empty() {
            return Err(Error::Provider(format!("{KEY_VAR} is empty")));
        }
        // The loop is synchronous and the trait is synchronous. One small runtime owned by the
        // provider lets `step` block on the async client without making the whole harness async.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|e| Error::Provider(format!("cannot start the request runtime: {e}")))?;
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            // A plain reqwest client sends no User-Agent, and OpenCode's edge answers that
            // with a Cloudflare 1010 rather than a 401. Named, and carrying no key or version
            // of the secret.
            .user_agent(concat!("cinnabar/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| Error::Provider(format!("cannot build the HTTP client: {e}")))?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let session = format!("cinnabar-{}-{nanos:x}", std::process::id());
        Ok(OpenCodeGo {
            runtime,
            client,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            model: model.into(),
            key,
            session,
        })
    }

    fn endpoint(&self) -> String {
        format!("{}/chat/completions", self.base_url)
    }

    /// The request body for one turn: the prompt as the user message, the previous step's
    /// `look` pictures attached as images, and every sprite-room tool as an OpenAI function.
    fn request_body(&self, turn: &Turn<'_>) -> Value {
        let images: Vec<&str> = turn
            .observations
            .iter()
            .flat_map(|o| o.images.iter())
            .map(String::as_str)
            .collect();
        let message = if images.is_empty() {
            json!({"role": "user", "content": turn.prompt})
        } else {
            let mut parts = vec![json!({"type": "text", "text": turn.prompt})];
            for path in images {
                // A missing picture is left out rather than failing the step: `look` already
                // said in its text what it drew, and the next step still works without it.
                if let Ok(bytes) = std::fs::read(path) {
                    parts.push(json!({
                        "type": "image_url",
                        "image_url": {"url": format!("data:image/png;base64,{}", base64(&bytes))}
                    }));
                }
            }
            json!({"role": "user", "content": parts})
        };
        let tools: Vec<Value> = tools::schemas()
            .into_iter()
            .map(|schema| json!({"type": "function", "function": schema}))
            .collect();
        json!({
            "model": self.model,
            "messages": [message],
            "tools": tools,
            "tool_choice": "auto"
        })
    }

    async fn post(&self, body: &Value) -> Result<Reply> {
        let url = self.endpoint();
        let mut attempt = 0;
        loop {
            attempt += 1;
            let response = self
                .client
                .post(&url)
                .bearer_auth(&self.key)
                .header("x-opencode-session", &self.session)
                .json(body)
                .send()
                .await;
            let response = match response {
                Ok(response) => response,
                Err(e) if e.is_connect() && attempt <= REQUEST_RETRIES => {
                    // Never reached the server, so retrying cannot double-bill.
                    tokio::time::sleep(retry_delay(attempt)).await;
                    continue;
                }
                Err(e) => {
                    return Err(Error::Provider(format!(
                        "request to {url} failed: {}",
                        error_chain(&e)
                    )));
                }
            };
            let status = response.status();
            let text = response.text().await.map_err(|e| {
                Error::Provider(format!("could not read the reply from {url}: {e}"))
            })?;
            if !status.is_success() {
                // Go's gateway answers 503 when its admission is having a moment. Those, and
                // rate limits, are before the model runs, so a short backoff costs no tokens.
                if retryable_status(status.as_u16()) && attempt <= REQUEST_RETRIES {
                    tokio::time::sleep(retry_delay(attempt)).await;
                    continue;
                }
                let snippet: String = text.chars().take(500).collect();
                return Err(Error::Provider(format!(
                    "{url} returned {status}: {snippet}"
                )));
            }
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            return parse_response(&text, &self.model, now);
        }
    }
}

impl Painter for OpenCodeGo {
    fn step(&mut self, turn: &Turn<'_>) -> Result<Option<Reply>> {
        let body = self.request_body(turn);
        let reply = self.runtime.block_on(self.post(&body))?;
        Ok(Some(reply))
    }

    fn model(&self) -> String {
        self.model.clone()
    }
}

// --- the reply, parsed ---------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct ChatResponse {
    #[serde(default)]
    choices: Vec<Choice>,
    #[serde(default)]
    usage: Option<ApiUsage>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    message: Message,
}

#[derive(Debug, Deserialize)]
struct Message {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<ToolCall>,
}

#[derive(Debug, Deserialize)]
struct ToolCall {
    function: FunctionCall,
}

#[derive(Debug, Deserialize)]
struct FunctionCall {
    name: String,
    #[serde(default)]
    arguments: String,
}

#[derive(Debug, Deserialize)]
struct ApiUsage {
    #[serde(default)]
    prompt_tokens: Option<u64>,
    #[serde(default)]
    completion_tokens: Option<u64>,
    #[serde(default)]
    cost: Option<f64>,
    #[serde(default)]
    opencode: Option<OcUsage>,
}

#[derive(Debug, Deserialize)]
struct OcUsage {
    #[serde(default)]
    billing_source: Option<String>,
    #[serde(default)]
    list_cost: Option<f64>,
    #[serde(default)]
    allowance: Option<f64>,
    #[serde(default)]
    estimated: Option<bool>,
    #[serde(default)]
    tokens: Option<OcTokens>,
}

#[derive(Debug, Deserialize)]
struct OcTokens {
    #[serde(default)]
    input: Option<u64>,
    #[serde(default)]
    output: Option<u64>,
    #[serde(default)]
    reasoning: Option<u64>,
    #[serde(default)]
    cache_read: Option<u64>,
    #[serde(default)]
    cache_write_5m: Option<u64>,
    #[serde(default)]
    cache_write_1h: Option<u64>,
}

/// An error and its causes on one line, because reqwest's own Display says only "error sending
/// request" and the reason underneath is the part a person can act on.
fn error_chain(error: &dyn std::error::Error) -> String {
    let mut out = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        out.push_str(&format!(": {cause}"));
        source = cause.source();
    }
    out
}

/// Turn one Chat Completions response body into a `Reply`, including the cost record. `now_unix`
/// is passed in so the peak/off-peak estimate is testable without waiting for a clock.
pub fn parse_response(body: &str, model: &str, now_unix: u64) -> Result<Reply> {
    let response: ChatResponse = serde_json::from_str(body)
        .map_err(|e| Error::Provider(format!("the reply was not chat completion JSON: {e}")))?;
    let Some(choice) = response.choices.into_iter().next() else {
        return Err(Error::Provider("the reply had no choices".into()));
    };
    let calls: Vec<RawCall> = choice
        .message
        .tool_calls
        .into_iter()
        .map(|call| {
            let raw = call.function.arguments;
            let args = if raw.trim().is_empty() {
                Value::Null
            } else {
                // Invalid JSON stays as a string so the harness refuses it by name instead of
                // pretending the model sent an object.
                serde_json::from_str(&raw).unwrap_or(Value::String(raw))
            };
            RawCall {
                tool: call.function.name,
                args,
            }
        })
        .collect();
    let usage = response.usage.map(|api| usage_of(api, model, now_unix));
    Ok(Reply {
        text: choice.message.content.unwrap_or_default(),
        calls,
        usage,
    })
}

fn usage_of(api: ApiUsage, model: &str, now_unix: u64) -> Usage {
    let oc = api.opencode;
    let tokens = oc.as_ref().and_then(|o| o.tokens.as_ref());
    let cache_read = tokens.and_then(|t| t.cache_read);
    let cache_write = tokens.and_then(|t| match (t.cache_write_5m, t.cache_write_1h) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    });
    let prompt_tokens = api.prompt_tokens.unwrap_or_else(|| {
        tokens.map_or(0, |t| {
            t.input.unwrap_or(0)
                + t.cache_read.unwrap_or(0)
                + t.cache_write_5m.unwrap_or(0)
                + t.cache_write_1h.unwrap_or(0)
        })
    });
    let completion_tokens = api
        .completion_tokens
        .or_else(|| tokens.and_then(|t| t.output))
        .unwrap_or(0);

    // Our own estimate: billed input excludes cache reads and writes, cache reads have their
    // own rate, and output includes reasoning.
    let uncached_input = tokens.and_then(|t| t.input).unwrap_or(prompt_tokens);
    let cached = cache_read.unwrap_or(0);
    let output = tokens.and_then(|t| t.output).unwrap_or(completion_tokens);
    let estimated_usd = if prompt_tokens > 0 || completion_tokens > 0 {
        Some(estimate_flash_cost(
            now_unix,
            uncached_input,
            cached,
            output,
        ))
    } else {
        None
    };

    Usage {
        model: model.to_string(),
        prompt_tokens,
        completion_tokens,
        reasoning_tokens: tokens.and_then(|t| t.reasoning),
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
        cost_usd: api.cost,
        list_cost_usd: oc.as_ref().and_then(|o| o.list_cost),
        allowance_usd: oc.as_ref().and_then(|o| o.allowance),
        estimated_usd,
        billing_source: oc.as_ref().and_then(|o| o.billing_source.clone()),
        estimated_by_api: oc.as_ref().and_then(|o| o.estimated),
    }
}

/// DeepSeek V4.1 Flash's peak window: 01:00-04:00 and 06:00-10:00 UTC, Monday to Friday. All
/// other hours, including weekends, are off-peak (OpenCode Console rate card).
pub fn is_peak(unix: u64) -> bool {
    let day = unix / 86_400;
    // 1970-01-01 was a Thursday; with Sunday = 0 this gives Monday = 1 and so on.
    let weekday = (day + 4) % 7;
    let hour = (unix % 86_400) / 3_600;
    (1..=5).contains(&weekday) && ((1..4).contains(&hour) || (6..10).contains(&hour))
}

/// Estimated US dollars for one DeepSeek V4.1 Flash request at the published per-million rates:
/// input $0.15/$0.30, cache read $0.003/$0.006, output $0.60/$1.20 (off-peak/peak).
pub fn estimate_flash_cost(unix: u64, uncached_input: u64, cache_read: u64, output: u64) -> f64 {
    let (input_rate, cache_rate, output_rate) = if is_peak(unix) {
        (0.30, 0.006, 1.20)
    } else {
        (0.15, 0.003, 0.60)
    };
    (uncached_input as f64 * input_rate
        + cache_read as f64 * cache_rate
        + output as f64 * output_rate)
        / 1_000_000.0
}

/// Standard base64 with padding, for attaching `look` PNGs as data URLs. Hand-written because it
/// is twenty lines and one less dependency in the image's build.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn usage_reply_body() -> String {
        json!({
            "id": "x",
            "object": "chat.completion",
            "model": "deepseek-v4.1-flash",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": "ok",
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {"name": "px", "arguments": "{\"x\":1,\"y\":2,\"c\":\"clay_4\"}"}
                    }]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {
                "prompt_tokens": 1200,
                "completion_tokens": 300,
                "cost": 0.0,
                "opencode": {
                    "billing_source": "go",
                    "list_cost": 0.00412,
                    "allowance": 0.00412,
                    "estimated": false,
                    "tokens": {"input": 200, "output": 300, "reasoning": 120, "cache_read": 1000, "cache_write_5m": 0, "cache_write_1h": 0}
                }
            }
        })
        .to_string()
    }

    #[test]
    fn a_reply_carries_tool_calls_and_every_cost_field() {
        let reply = parse_response(&usage_reply_body(), "deepseek-v4.1-flash", 0).unwrap();
        assert_eq!(reply.text, "ok");
        assert_eq!(reply.calls.len(), 1);
        assert_eq!(reply.calls[0].tool, "px");
        assert_eq!(reply.calls[0].args, json!({"x": 1, "y": 2, "c": "clay_4"}));
        let usage = reply.usage.expect("usage is recorded");
        assert_eq!(usage.model, "deepseek-v4.1-flash");
        assert_eq!(usage.prompt_tokens, 1200);
        assert_eq!(usage.completion_tokens, 300);
        assert_eq!(usage.reasoning_tokens, Some(120));
        assert_eq!(usage.cache_read_tokens, Some(1000));
        assert_eq!(usage.cost_usd, Some(0.0));
        assert_eq!(usage.list_cost_usd, Some(0.00412));
        assert_eq!(usage.allowance_usd, Some(0.00412));
        assert_eq!(usage.billing_source.as_deref(), Some("go"));
        assert_eq!(usage.estimated_by_api, Some(false));
        // Off-peak (epoch 0 is a Thursday, 00:00 UTC): 200 * 0.15 + 1000 * 0.003 + 300 * 0.60
        // per million.
        let expected = (200.0 * 0.15 + 1000.0 * 0.003 + 300.0 * 0.60) / 1_000_000.0;
        assert!((usage.estimated_usd.unwrap() - expected).abs() < 1e-12);
    }

    #[test]
    fn an_unparseable_arguments_string_is_kept_as_a_string_for_the_harness_to_refuse() {
        let body = json!({
            "choices": [{"message": {"tool_calls": [
                {"function": {"name": "px", "arguments": "not json"}}
            ]}}]
        })
        .to_string();
        let reply = parse_response(&body, "m", 0).unwrap();
        assert_eq!(reply.calls[0].args, Value::String("not json".into()));
        assert!(reply.usage.is_none());
    }

    #[test]
    fn a_reply_with_no_choices_is_an_error_not_an_empty_step() {
        let err = parse_response(r#"{"choices":[]}"#, "m", 0).unwrap_err();
        assert!(err.to_string().contains("no choices"), "{err}");
    }

    #[test]
    fn peak_hours_are_weekdays_0100_0400_and_0600_1000_utc() {
        // 2026-12-16 is a Wednesday; 2026-12-19 is a Saturday.
        let wed_02 = 1_797_386_400; // 2026-12-16T02:00:00Z
        let wed_12 = wed_02 + 10 * 3600;
        let wed_05 = wed_02 + 3 * 3600;
        let sat_02 = 1_797_645_600; // 2026-12-19T02:00:00Z
        assert!(is_peak(wed_02));
        assert!(is_peak(wed_05 + 3600)); // 06:00
        assert!(!is_peak(wed_05)); // 05:00, gap between windows
        assert!(!is_peak(wed_12));
        assert!(!is_peak(sat_02));
        // Peak doubles the off-peak estimate for the same tokens.
        let off = estimate_flash_cost(wed_12, 1_000_000, 0, 1_000_000);
        let peak = estimate_flash_cost(wed_02, 1_000_000, 0, 1_000_000);
        assert!((off - 0.75).abs() < 1e-9, "{off}");
        assert!((peak - 1.50).abs() < 1e-9, "{peak}");
    }

    #[test]
    fn the_env_file_is_parsed_for_its_key_and_checked_for_mode_0600() {
        let dir = std::env::temp_dir().join(format!("cinnabar-provider-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".env");
        std::fs::write(
            &path,
            "# comment\nOTHER=1\nOPENCODE_GO_API_KEY=\"oc_sk_test\"\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            let err = load_key(Some(&path)).unwrap_err().to_string();
            assert!(err.contains("0600"), "{err}");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        // A test process may inherit the real key; only check parsing when it does not.
        if std::env::var(KEY_VAR).is_err() {
            assert_eq!(load_key(Some(&path)).unwrap(), "oc_sk_test");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn base64_matches_the_rfc_vector() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"hello"), "aGVsbG8=");
    }

    /// One HTTP exchange against a local listener: proves the real reqwest call sends the key,
    /// model and tools, and that the reply is parsed into calls and usage, with no network.
    #[test]
    fn a_step_posts_the_prompt_and_tools_and_returns_calls_and_cost() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            // Read headers and the body (Content-Length says how much).
            let body = loop {
                let n = stream.read(&mut chunk).unwrap();
                if n == 0 {
                    break String::new();
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&buf[..pos]).to_lowercase();
                    let len = headers
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    let have = buf.len() - (pos + 4);
                    if have >= len {
                        break String::from_utf8_lossy(&buf[pos + 4..pos + 4 + len]).to_string();
                    }
                }
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                usage_reply_body().len(),
                usage_reply_body()
            );
            stream.write_all(response.as_bytes()).unwrap();
            let request_headers = String::from_utf8_lossy(&buf).to_string();
            (request_headers, body)
        });

        let mut provider = OpenCodeGo::new(
            "deepseek-v4.1-flash",
            format!("http://127.0.0.1:{port}/inference/go/openai/v1"),
            "oc_sk_test",
        )
        .unwrap();
        let observations = [crate::painter::Observation {
            tool: "look".into(),
            args: Value::Null,
            text: "looked".into(),
            images: Vec::new(),
        }];
        let turn = Turn {
            step: 1,
            prompt: "paint a crate",
            observations: &observations,
        };
        let reply = provider.step(&turn).unwrap().unwrap();
        assert_eq!(reply.calls.len(), 1);
        assert_eq!(reply.usage.unwrap().list_cost_usd, Some(0.00412));

        let (headers, body) = server.join().unwrap();
        let lower = headers.to_lowercase();
        assert!(
            lower.contains("authorization: bearer oc_sk_test"),
            "{lower}"
        );
        let request: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(request["model"], "deepseek-v4.1-flash");
        assert_eq!(request["messages"][0]["content"], "paint a crate");
        let tools = request["tools"].as_array().unwrap();
        assert!(
            tools.iter().any(|t| t["function"]["name"] == "px"),
            "{tools:?}"
        );
        assert!(tools.iter().any(|t| t["function"]["name"] == "look"));
        assert!(
            lower.starts_with("post /inference/go/openai/v1/chat/completions"),
            "unexpected path: {headers}"
        );
    }
    #[test]
    fn gateway_errors_are_retried_and_client_errors_are_not() {
        for status in [429, 500, 502, 503, 504] {
            assert!(retryable_status(status), "{status}");
        }
        for status in [400, 401, 403, 404, 422] {
            assert!(!retryable_status(status), "{status}");
        }
        assert_eq!(retry_delay(1), Duration::from_secs(2));
        assert_eq!(retry_delay(2), Duration::from_secs(4));
        assert_eq!(retry_delay(9), Duration::from_secs(16));
    }
}
