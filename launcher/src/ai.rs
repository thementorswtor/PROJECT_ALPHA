//! "Configurar com IA": a recommendation for this PC from Claude, through the project's own
//! server (default; the API key lives there) or, as an advanced option, the player's own
//! Anthropic API key (raw HTTP to the Messages API: Rust has no official SDK). Both send the same
//! data, shown to the player first, and both come back as a `Proposal` that is validated against
//! the switch catalog and the hard rules and applied only item by item with the player's OK.
//! The request and response mapping is all in this file.
use crate::config::Config;
use crate::history::Run;
use crate::hw::Hardware;
use crate::rules::Recommendation;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Duration;

pub const API_URL: &str = "https://api.anthropic.com/v1/messages";
pub const API_VERSION: &str = "2026-10-21";
pub const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
pub const TIMEOUT: Duration = Duration::from_secs(120);
/// (id, label, $ per million input tokens, $ per million output tokens)
pub const MODELS: [(&str, &str, f64, f64); 3] = [
    ("claude-opus-5-5", "Opus 5.5", 4.0, 20.0),
    ("claude-sonnet-5-5", "Sonnet 5.5", 2.0, 10.0),
    ("claude-haiku-5-5", "Haiku 5.5", 0.10, 0.50),
];

/// What the player's language is called in a request.
pub fn lang_code(portuguese: bool) -> &'static str {
    if portuguese { "pt-BR" } else { "en" }
}

// ---------------------------------------------------------------- what is sent

/// The exit kinds the server knows (exitreason.rs ExitReason.kind).
const EXIT_KINDS: [&str; 8] = ["crash", "gpu_hung", "out_of_ram", "gpu_command", "menu_restart", "closed", "suspended", "unknown"];

/// Text that looks like a path (the server refuses the whole request over one): a backslash, a
/// drive, file://, %VAR%, ~/ or /a/b. Mirrors server/app/schemas.py `looks_like_path`.
pub fn looks_like_path(t: &str) -> bool {
    if t.contains('\\') || t.contains("file://") {
        return true;
    }
    let b = t.as_bytes();
    let seg = |s: &str| s.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-')).map(char::len_utf8).sum::<usize>();
    for i in 0..b.len() {
        if b[i].is_ascii_alphabetic() && b.get(i + 1) == Some(&b':') && b.get(i + 2) == Some(&b'/') && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
            return true;
        }
        let boundary = i == 0 || matches!(b[i - 1], b' ' | b'\t' | b'"' | b'\'' | b'=' | b'(' | b',' | b';');
        if boundary && b[i] == b'~' && b.get(i + 1) == Some(&b'/') {
            return true;
        }
        if boundary && b[i] == b'/' {
            let rest = &t[i + 1..];
            let n = seg(rest);
            if n > 0 && rest[n..].starts_with('/') && seg(&rest[n + 1..]) > 0 {
                return true;
            }
        }
    }
    if let Some(a) = t.find('%') {
        if let Some(z) = t[a + 1..].find('%') {
            let name = &t[a + 1..a + 1 + z];
            if name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return true;
            }
        }
    }
    false
}

/// Words that look like paths replaced, so a log line can go.
fn without_paths(t: &str) -> String {
    let s: String = t.chars().filter(|c| !c.is_control()).collect();
    let s = s.split(' ').map(|w| if looks_like_path(w) { "<caminho>" } else { w }).collect::<Vec<_>>().join(" ");
    if looks_like_path(&s) {
        String::new()
    } else {
        s
    }
}

/// The request body the project's server takes (`POST <server>/v1/recommend`, server/app/
/// schemas.py RecommendRequest); the BYOK path sends the same object as its user message. No
/// user names or paths: overrides whose value looks like a path are left out.
pub fn request_body(install_id: &str, version: &str, lang: &str, hw: &Hardware, cfg: &Config, history: &[(Run, Option<String>)]) -> Value {
    let hist: Vec<Value> = history
        .iter()
        .take(5)
        .map(|(r, budget)| {
            let kind = if EXIT_KINDS.contains(&r.reason.kind.as_str()) { r.reason.kind.as_str() } else { "unknown" };
            let text: String = without_paths(&r.reason.title).chars().take(200).collect();
            let budget: String = budget.as_deref().map(without_paths).unwrap_or_default().chars().take(300).collect();
            json!({
                "date": r.started,
                "duration_s": r.seconds,
                "exit_reason": kind,
                "exit_text": text,
                "avg_fps": r.fps.map(|f| ((f.average as f64 * 10.).round() / 10.).clamp(0., 10_000.)),
                "budget_line": budget,
            })
        })
        .collect();
    let overrides: BTreeMap<&String, &String> = cfg.overrides.iter().filter(|(k, v)| v.len() <= 200 && !looks_like_path(v) && k.len() <= 72 && k.starts_with("VICTORY_")).take(200).collect();
    let digits = !hw.windows.build.is_empty() && hw.windows.build.chars().all(|c| c.is_ascii_digit() || c == '.');
    let build = if digits { hw.windows.build.clone() } else { hw.windows.build_number.to_string() };
    let clip = |t: &str, n: usize| -> String { without_paths(t).chars().take(n).collect() };
    let framegen = if ["0", "2", "3", "4", "5", "6"].contains(&cfg.framegen.as_str()) { cfg.framegen.clone() } else { "0".into() };
    let rebar = match hw.resizable_bar.as_str() {
        "ligado" | "on" => "on",
        "desligado" | "off" => "off",
        _ => "unknown",
    };
    json!({
        "install_id": install_id,
        "launcher_version": version,
        "lang": lang,
        "hardware": {
            "gpu": { "name": clip(&hw.gpu.name, 128), "vendor": clip(&hw.gpu.vendor, 32), "vram_gb": hw.gpu.vram_gb, "rtx_generation": hw.gpu.rtx_generation.min(99), "driver": clip(&hw.gpu.driver, 32) },
            "ram_gb": hw.ram.total_gb,
            "pagefile_gb": hw.pagefile.total_gb,
            "cpu": { "name": clip(&hw.cpu.name, 128), "cores": hw.cpu.cores, "logical": hw.cpu.logical, "avx2": hw.cpu.avx2 },
            "windows_build": build,
            "hags": hw.hags,
            "rebar": rebar,
        },
        "current": {
            "console": cfg.console,
            "dlss": cfg.dlss,
            "framegen": framegen,
            "ray_tracing": cfg.ray_tracing,
            "mip_drop": cfg.mip_drop,
            "residency": if cfg.residency_off { "off" } else { "on" },
            "keyboard_mouse": cfg.mnk,
            "overrides": overrides,
            "graphics": current_graphics(cfg),
        },
        "history": hist,
    })
}

/// The Gráficos page's own items as the server takes them (values outside its lists go back to
/// the game's default).
fn current_graphics(cfg: &Config) -> Value {
    let aniso = if ANISOTROPY.contains(&cfg.anisotropy.as_str()) { cfg.anisotropy.as_str() } else { "" };
    let fps = if FPS_LIMITS.contains(&cfg.fps_limit.as_str()) { cfg.fps_limit.as_str() } else { "" };
    json!({ "anisotropy": aniso, "fps_limit": fps, "vsync": cfg.vsync, "effects_off": crate::graphics::tidy(&cfg.effects_off) })
}

/// server/app/schemas.py ANISOTROPY / FPS_LIMITS.
const ANISOTROPY: [&str; 5] = ["", "2", "4", "8", "16"];
const FPS_LIMITS: [&str; 5] = ["", "40", "60", "120", "none"];

/// The last line of a run's err.log that names the VRAM budget, with folders and the user name
/// replaced (or None).
pub fn budget_line(err_log: &std::path::Path, folders: &[(String, &str)]) -> Option<String> {
    let text = std::fs::read_to_string(err_log).ok()?;
    let line = text.lines().rev().find(|l| l.to_ascii_lowercase().contains("budget"))?;
    let line: String = crate::exitreason::strip_ansi(line).trim().chars().take(300).collect();
    Some(crate::report::scrub(&line, folders))
}

/// The JSON schema of an answer (strict: every field required, no others).
pub fn schema() -> Value {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let settings_fields = ["console", "dlss", "framegen", "ray_tracing", "mip_drop", "residency", "keyboard_mouse"];
    let mut reasons = serde_json::Map::new();
    for f in settings_fields {
        reasons.insert(f.into(), json!({ "type": "string" }));
    }
    let effects: Vec<&str> = crate::graphics::EFFECTS.iter().map(|e| e.key).collect();
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["summary", "settings", "reasons", "switches", "warnings", "graphics"],
        "properties": {
            "summary": s("Two or three sentences for the player."),
            "settings": {
                "type": "object",
                "additionalProperties": false,
                "required": settings_fields,
                "properties": {
                    "console": { "type": "string", "enum": ["series-s", "series-x"] },
                    "dlss": { "type": "string", "enum": ["off", "dlaa", "quality", "balanced", "performance"] },
                    "framegen": { "type": "string", "enum": ["0", "2", "3", "4", "5", "6"] },
                    "ray_tracing": { "type": "boolean" },
                    "mip_drop": { "type": "string", "enum": ["auto", "0", "1", "2", "3"] },
                    "residency": { "type": "string", "enum": ["off", "on"] },
                    "keyboard_mouse": { "type": "boolean" }
                }
            },
            "reasons": { "type": "object", "additionalProperties": false, "required": settings_fields, "properties": reasons },
            "switches": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["name", "value", "reason"],
                    "properties": { "name": s("A VICTORY_* name from the catalog"), "value": { "type": "string" }, "reason": { "type": "string" } }
                }
            },
            "warnings": { "type": "array", "items": { "type": "string" } },
            "graphics": {
                "type": "object",
                "additionalProperties": false,
                "required": ["anisotropy", "fps_limit", "vsync", "effects_off", "reason"],
                "properties": {
                    "anisotropy": { "type": "string", "enum": ANISOTROPY },
                    "fps_limit": { "type": "string", "enum": FPS_LIMITS },
                    "vsync": { "type": "boolean" },
                    "effects_off": { "type": "array", "items": { "type": "string", "enum": effects } },
                    "reason": { "type": "string" }
                }
            }
        }
    })
}

/// The fixed instructions and the switch catalog (the cached part of a BYOK request).
pub fn system_prompt(lang: &str) -> String {
    let mut s = String::from(
        "You are the configuration assistant of the Project Alpha launcher, which starts a console-game compatibility runtime (victory.exe) on Windows PCs with NVIDIA cards. \
From the player's hardware, current settings and recent runs, propose the settings and VICTORY_* switches that keep the game stable first and fast second.\n\n\
Facts measured in this project:\n\
- On an 8 GB card with 16 GB of RAM, VRAM over budget spills into locked shared system RAM; the device hangs (DXGI device removed) or allocation fails with E_OUTOFMEMORY.\n\
- Series S + DLSS performance + no frame generation + no ray tracing + mip drop 1 ran stable for 23 minutes at about 17-28 fps on an RTX 4060 8 GB with 16 GB RAM.\n\
- Frame generation, ray tracing and Series X each exhausted memory on 8 GB VRAM / 16 GB RAM.\n\
- VICTORY_RESIDENCY_PRIORITY is experimental. A per-frame texture upgrade cap was tried and reverted.\n\
- graphics (the launcher's Graphics page): anisotropy \"\" (the game's) or 2-16, costs no VRAM; fps_limit \"\" (the game's 30) only helps above 30 fps; \
vsync only with an fps_limit above 30 and no frame generation; effects_off only from the schema's list. In a 48-run test on an RTX 4060 8 GB, leaving out \
\"ao\" saved about 2%, the others were within noise and none broke the picture; with ray tracing off, \"farshadow\" and \"rtshadow\" draw nothing useful. \
Below 8 GB of VRAM or under 25 fps, leave out \"ao\" and \"volbeams\". Give one reason for the graphics choices in graphics.reason.\n\n\
Rules: only use switch names that exist in the catalog below, with values of the kind it gives; propose few switches, only with a clear reason; prefer stability; \
when the history shows a crash or out-of-memory end, lean lighter. Explain each choice in one short sentence. Never mention specific game titles. ",
    );
    s += if lang == "en" { "Write every text field in English.\n\n" } else { "Write every text field in Brazilian Portuguese.\n\n" };
    s += "Switch catalog (name | kind | default | description):\n";
    for sw in crate::switches::catalog() {
        let d: String = sw.description.chars().take(160).collect();
        s += &format!("{} | {} | {} | {}\n", sw.name, sw.kind, sw.default.as_deref().unwrap_or("-"), d);
    }
    s
}

/// Headers and body of a BYOK Messages request. `fallbacks`: the server-side refusal fallback
/// (not offered for Haiku 5.5, which has none).
pub fn messages_request(model: &str, fallbacks: bool, lang: &str, user: &Value) -> (Vec<(&'static str, String)>, Value) {
    let fallbacks = fallbacks && model != "claude-haiku-5-5";
    let mut headers = vec![("anthropic-version", API_VERSION.to_string()), ("content-type", "application/json".to_string())];
    let mut body = json!({
        "model": model,
        "max_tokens": 16000,
        "output_config": { "effort": "medium", "format": { "type": "json_schema", "schema": schema() } },
        "system": [{ "type": "text", "text": system_prompt(lang), "cache_control": { "type": "ephemeral" } }],
        "messages": [{ "role": "user", "content": format!("Player data (JSON):\n{}", serde_json::to_string_pretty(user).unwrap_or_default()) }],
    });
    if fallbacks {
        headers.push(("anthropic-beta", FALLBACK_BETA.to_string()));
        body["fallbacks"] = json!("default");
    }
    (headers, body)
}

/// A tiny request that only checks the key and the model.
pub fn test_request(model: &str) -> Value {
    json!({ "model": model, "max_tokens": 16, "messages": [{ "role": "user", "content": "ping" }] })
}

// ---------------------------------------------------------------- what comes back

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Settings {
    pub console: String,
    pub dlss: String,
    /// "0" or the multiplier "2".."6".
    pub framegen: String,
    pub ray_tracing: bool,
    /// "auto" or "0".."3".
    pub mip_drop: String,
    /// "off" (VICTORY_RESIDENCY_PRIORITY=0, the launcher's default) or "on" (eviction by priority).
    pub residency: String,
    pub keyboard_mouse: bool,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct SwitchProposal {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Default)]
pub struct GraphicsProposal {
    #[serde(default)]
    pub anisotropy: String,
    #[serde(default)]
    pub fps_limit: String,
    #[serde(default)]
    pub vsync: bool,
    #[serde(default)]
    pub effects_off: Vec<String>,
    #[serde(default)]
    pub reason: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Proposal {
    pub summary: String,
    pub settings: Settings,
    #[serde(default)]
    pub reasons: BTreeMap<String, String>,
    #[serde(default)]
    pub switches: Vec<SwitchProposal>,
    #[serde(default)]
    pub warnings: Vec<String>,
    /// The Gráficos page's items (None from a server or cache that predates them).
    #[serde(default)]
    pub graphics: Option<GraphicsProposal>,
    /// The server's answer names the model and whether it came from its cache.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub cached: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Usage {
    /// Estimated cost in dollars (cache reads at a tenth, writes at 1.25x of the input price).
    pub fn cost(&self, model: &str) -> f64 {
        let (_, _, i, o) = MODELS.iter().find(|m| m.0 == model).copied().unwrap_or(MODELS[0]);
        (self.input as f64 * i + self.cache_read as f64 * i * 0.1 + self.cache_write as f64 * i * 1.25 + self.output as f64 * o) / 1e6
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The model declined (stop_reason "refusal"): the rules stay.
    Refused,
    /// The answer did not fit in max_tokens.
    TooLong,
    /// 401/403.
    BadKey,
    /// 429, with the seconds to wait when the server said.
    RateLimited(Option<u64>),
    /// The project's server: this PC (or, with `network`, this IP) used its requests for the UTC
    /// day (429 {"error":"rate_limit","scope":"install"|"ip"}); `secs` until they come back.
    DailyLimit { network: bool, secs: Option<u64> },
    /// The project's server has no budget left today (503 {"error":"budget"}).
    NoBudget,
    /// 5xx/529 or no connection, after the retries.
    Unavailable(String),
    /// 400/422 and anything else, with the message.
    Other(String),
}

impl Failure {
    pub fn text(&self, en: bool) -> String {
        match (self, en) {
            (Failure::Refused, false) => "A IA recusou o pedido; as regras do launcher continuam valendo.".into(),
            (Failure::Refused, true) => "The AI declined the request; the launcher's rules stay in charge.".into(),
            (Failure::TooLong, false) => "A resposta passou do limite de tamanho; tente de novo.".into(),
            (Failure::TooLong, true) => "The answer went over the size limit; try again.".into(),
            (Failure::BadKey, false) => "Chave inválida (ou sem acesso a esse modelo).".into(),
            (Failure::BadKey, true) => "Invalid key (or no access to that model).".into(),
            (Failure::RateLimited(s), false) => format!("Limite atingido{}.", s.map(|s| format!("; tente de novo em {s} s")).unwrap_or_else(|| " (limite diário do servidor)".into())),
            (Failure::RateLimited(s), true) => format!("Rate limit reached{}.", s.map(|s| format!("; try again in {s} s")).unwrap_or_else(|| " (the server's daily limit)".into())),
            (Failure::DailyLimit { network, secs }, false) => format!(
                "Os pedidos de hoje {} acabaram (limite diário do servidor). Eles voltam {}, à meia-noite UTC; ou use \"Minha chave (avançado)\". As regras do launcher continuam valendo.",
                if *network { "desta rede" } else { "deste PC" },
                secs.map(|s| format!("em {}", hm(s))).unwrap_or_else(|| "amanhã".into()),
            ),
            (Failure::DailyLimit { network, secs }, true) => format!(
                "{} used today's requests (the server's daily limit). They come back {}, at midnight UTC; or use \"My own key (advanced)\". The launcher's rules stay in charge.",
                if *network { "This network" } else { "This PC" },
                secs.map(|s| format!("in {}", hm(s))).unwrap_or_else(|| "tomorrow".into()),
            ),
            (Failure::NoBudget, false) => "O servidor está sem crédito hoje; as regras do launcher continuam valendo.".into(),
            (Failure::NoBudget, true) => "The server is out of credit today; the launcher's rules stay in charge.".into(),
            (Failure::Unavailable(e), false) => format!("Sem resposta ({e}); as regras do launcher continuam valendo."),
            (Failure::Unavailable(e), true) => format!("No answer ({e}); the launcher's rules stay in charge."),
            (Failure::Other(e), _) => e.clone(),
        }
    }

    /// Whether "Try again" can work now (not when the day's requests or credit are used up).
    pub fn retry_helps(&self) -> bool {
        !matches!(self, Failure::DailyLimit { .. } | Failure::NoBudget)
    }
}

/// "6 h 12 min" / "12 min".
fn hm(secs: u64) -> String {
    let m = secs.div_ceil(60);
    let (h, m) = (m / 60, m % 60);
    match h {
        0 => format!("{m} min"),
        _ if m == 0 => format!("{h} h"),
        _ => format!("{h} h {m} min"),
    }
}

/// A Messages API response body (HTTP 200): stop_reason first; on end_turn the first text block
/// is the JSON answer (thinking and fallback blocks are skipped).
pub fn parse_messages(body: &str) -> Result<(Proposal, Usage, String), Failure> {
    let v: Value = serde_json::from_str(body).map_err(|e| Failure::Other(tf!("resposta ilegível: {e}", "unreadable answer: {e}")))?;
    let usage = Usage {
        input: v["usage"]["input_tokens"].as_u64().unwrap_or(0),
        output: v["usage"]["output_tokens"].as_u64().unwrap_or(0),
        cache_read: v["usage"]["cache_read_input_tokens"].as_u64().unwrap_or(0),
        cache_write: v["usage"]["cache_creation_input_tokens"].as_u64().unwrap_or(0),
    };
    let model = v["model"].as_str().unwrap_or("").to_string();
    match v["stop_reason"].as_str() {
        Some("refusal") => return Err(Failure::Refused),
        Some("max_tokens") => return Err(Failure::TooLong),
        Some("end_turn") => {}
        other => return Err(Failure::Other(tf!("stop_reason inesperado: {}", "unexpected stop_reason: {}", other.unwrap_or("?")))),
    }
    let text = v["content"]
        .as_array()
        .and_then(|blocks| blocks.iter().find(|b| b["type"] == "text").and_then(|b| b["text"].as_str()))
        .ok_or_else(|| Failure::Other(t!("a resposta não tem texto", "the answer has no text").into()))?;
    let p: Proposal = serde_json::from_str(text).map_err(|e| Failure::Other(tf!("JSON da resposta fora do formato: {e}", "the answer's JSON is not in the expected shape: {e}")))?;
    Ok((p, usage, model))
}

/// An error response: (status, retry-after header, body) to a Failure.
pub fn failure(status: u16, retry_after: Option<&str>, body: &str, server: bool) -> Failure {
    let msg = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().or(v["error"].as_str()).or(v["detail"].as_str()).map(str::to_string))
        .unwrap_or_else(|| body.chars().take(200).collect());
    let secs = retry_after.and_then(|s| s.trim().parse().ok());
    if server {
        // server/app/main.py answers {"error": code, ...}
        return match (status, msg.as_str()) {
            (429, _) => {
                let network = serde_json::from_str::<Value>(body).ok().is_some_and(|v| v["scope"] == "ip");
                Failure::DailyLimit { network, secs }
            }
            (503, "budget") => Failure::NoBudget,
            (503, _) => Failure::RateLimited(secs),
            (422, "refused") => Failure::Refused,
            (422, _) => Failure::Other(tf!("O servidor recusou os dados (422 {msg}).", "The server refused the data (422 {msg}).")),
            (403, _) => Failure::Other(t!("O servidor não aceitou este launcher (403); atualize o launcher.", "The server did not accept this launcher (403); update the launcher.").into()),
            (413, _) => Failure::Other(t!("Dados grandes demais para o servidor (413).", "Data too large for the server (413).").into()),
            (500..=599, m) => Failure::Unavailable(format!("HTTP {status} {m}")),
            _ => Failure::Other(format!("HTTP {status}: {msg}")),
        };
    }
    match status {
        401 | 403 => Failure::BadKey,
        429 => Failure::RateLimited(secs),
        500..=599 => Failure::Unavailable(format!("HTTP {status}")),
        _ => Failure::Other(format!("HTTP {status}: {msg}")),
    }
}

fn retryable(f: &Failure) -> bool {
    matches!(f, Failure::Unavailable(_))
}

// ---------------------------------------------------------------- transport

pub struct Answer {
    pub proposal: Proposal,
    pub usage: Option<Usage>,
    pub model: String,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(TIMEOUT).build()
}

fn read(r: Result<ureq::Response, ureq::Error>) -> Result<String, (u16, Option<String>, String)> {
    match r {
        Ok(resp) => resp.into_string().map_err(|e| (0, None, e.to_string())),
        Err(ureq::Error::Status(code, resp)) => {
            let ra = resp.header("retry-after").map(str::to_string);
            Err((code, ra, resp.into_string().unwrap_or_default()))
        }
        Err(ureq::Error::Transport(t)) => Err((0, None, t.to_string())),
    }
}

/// The project's server: one retry on 5xx or no connection.
pub fn ask_server(url: &str, version: &str, body: &Value) -> Result<Answer, Failure> {
    let endpoint = format!("{}/v1/recommend", url.trim_end_matches('/'));
    let mut last = Failure::Unavailable("?".into());
    for attempt in 0..2 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(2));
        }
        let r = agent().post(&endpoint).set("X-Project-Alpha", version).set("content-type", "application/json").send_string(&body.to_string());
        match read(r) {
            Ok(text) => {
                let p: Proposal = serde_json::from_str(&text).map_err(|e| Failure::Other(tf!("resposta do servidor fora do formato: {e}", "the server's answer is not in the expected shape: {e}")))?;
                let model = p.model.clone().unwrap_or_default();
                return Ok(Answer { proposal: p, usage: None, model });
            }
            Err((0, _, e)) => last = Failure::Unavailable(e),
            Err((code, ra, b)) => last = failure(code, ra.as_deref(), &b, true),
        }
        if !retryable(&last) {
            break;
        }
    }
    Err(last)
}

/// The player's own key: up to two retries with backoff on 5xx/529 or no connection.
pub fn ask_anthropic(key: &str, model: &str, fallbacks: bool, lang: &str, user: &Value) -> Result<Answer, Failure> {
    let (headers, body) = messages_request(model, fallbacks, lang, user);
    let mut last = Failure::Unavailable("?".into());
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(2u64 << attempt));
        }
        let mut req = agent().post(API_URL).set("x-api-key", key);
        for (k, v) in &headers {
            req = req.set(k, v);
        }
        match read(req.send_string(&body.to_string())) {
            Ok(text) => {
                let (proposal, usage, served) = parse_messages(&text)?;
                return Ok(Answer { proposal, usage: Some(usage), model: if served.is_empty() { model.into() } else { served } });
            }
            Err((0, _, e)) => last = Failure::Unavailable(e),
            Err((code, ra, b)) => last = failure(code, ra.as_deref(), &b, false),
        }
        if !retryable(&last) {
            break;
        }
    }
    Err(last)
}

/// "Testar chave": Ok(model that answered).
pub fn test_key(key: &str, model: &str) -> Result<String, Failure> {
    let r = agent().post(API_URL).set("x-api-key", key).set("anthropic-version", API_VERSION).set("content-type", "application/json").send_string(&test_request(model).to_string());
    match read(r) {
        Ok(text) => Ok(serde_json::from_str::<Value>(&text).ok().and_then(|v| v["model"].as_str().map(str::to_string)).unwrap_or_else(|| model.into())),
        Err((0, _, e)) => Err(Failure::Unavailable(e)),
        Err((code, ra, b)) => Err(failure(code, ra.as_deref(), &b, false)),
    }
}

// ---------------------------------------------------------------- key storage

pub fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                s.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

pub fn unb64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let s = s.trim().trim_end_matches('=').as_bytes();
    let mut out = Vec::new();
    for c in s.chunks(4) {
        let mut n = 0u32;
        for (k, b) in c.iter().enumerate() {
            n |= val(*b)? << (18 - 6 * k);
        }
        out.push((n >> 16) as u8);
        if c.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if c.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// The key encrypted for this Windows user (DPAPI), as stored in project-alpha.json.
pub fn seal_key(key: &str) -> Option<String> {
    crate::win::dpapi_protect(key.trim().as_bytes()).map(|b| b64(&b))
}

pub fn open_key(stored: &str) -> Option<String> {
    if stored.is_empty() {
        return None;
    }
    String::from_utf8(crate::win::dpapi_unprotect(&unb64(stored)?)?).ok()
}

/// A random UUID (v4) for `install_id`.
pub fn new_install_id() -> String {
    let mut b = crate::win::random_bytes(16);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

// ---------------------------------------------------------------- validation and the diff

/// One line of the diff the player approves.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// "console", "dlss", ... or a VICTORY_* name.
    pub key: String,
    pub current: String,
    pub proposed: String,
    pub reason: String,
    /// Against the hard rules for this PC: shown as a warning and left unticked.
    pub risky: bool,
    pub checked: bool,
}

/// The proposal checked: switches not in the catalog, values of the wrong kind and enum values
/// outside the schema are dropped (listed in the second value); settings the hard rules forbid
/// here stay but are marked risky and unticked.
pub fn validate(p: &Proposal, cfg: &Config, rec: Option<&Recommendation>) -> (Vec<Item>, Vec<String>) {
    let mut items = Vec::new();
    let mut dropped = Vec::new();
    let s = &p.settings;
    let reason = |k: &str| p.reasons.get(k).cloned().unwrap_or_default();
    let mip = if s.mip_drop == "adaptive" { "auto".to_string() } else { s.mip_drop.clone() };
    let fg = s.framegen.clone();
    let fg_ok = ["0", "2", "3", "4", "5", "6"].contains(&fg.as_str());
    let risky = rec.map(|r| crate::rules::risky(&r.settings, &s.console, &fg, s.ray_tracing)).unwrap_or_default();
    let mut push = |key: &str, current: String, proposed: String, ok: bool, is_risky: bool| {
        if !ok {
            dropped.push(format!("{key} = {proposed}"));
        } else if current != proposed {
            items.push(Item { key: key.into(), current, proposed, reason: reason(key), risky: is_risky, checked: !is_risky });
        }
    };
    let yes = |b: bool| if b { "1".to_string() } else { "0".to_string() };
    push("console", cfg.console.clone(), s.console.clone(), ["series-s", "series-x"].contains(&s.console.as_str()), risky.contains(&"Series X"));
    push("dlss", cfg.dlss.clone(), s.dlss.clone(), crate::rules::DLSS_MODES.contains(&s.dlss.as_str()), false);
    push("framegen", cfg.framegen.clone(), fg, fg_ok, risky.contains(&"framegen"));
    push("ray_tracing", yes(cfg.ray_tracing), yes(s.ray_tracing), true, risky.contains(&"ray tracing"));
    push("mip_drop", cfg.mip_drop.clone(), mip.clone(), ["auto", "0", "1", "2", "3"].contains(&mip.as_str()), false);
    let res_ok = s.residency == "on" || s.residency == "off";
    push("residency", (if cfg.residency_off { "off" } else { "on" }).to_string(), s.residency.clone(), res_ok, s.residency == "on");
    push("keyboard_mouse", yes(cfg.mnk), yes(s.keyboard_mouse), true, false);
    if let Some(g) = &p.graphics {
        let why = g.reason.clone();
        let mut gpush = |key: &str, current: String, proposed: String, ok: bool| {
            if !ok {
                dropped.push(format!("{key} = {proposed}"));
            } else if current != proposed {
                items.push(Item { key: key.into(), current, proposed, reason: why.clone(), risky: false, checked: true });
            }
        };
        gpush("anisotropy", cfg.anisotropy.clone(), g.anisotropy.clone(), ANISOTROPY.contains(&g.anisotropy.as_str()));
        gpush("fps_limit", cfg.fps_limit.clone(), g.fps_limit.clone(), FPS_LIMITS.contains(&g.fps_limit.as_str()));
        gpush("vsync", yes(cfg.vsync), yes(g.vsync), true);
        let known = g.effects_off.iter().all(|k| crate::graphics::EFFECTS.iter().any(|e| e.key == k));
        let fx = |v: &[String]| crate::graphics::tidy(v).join(",");
        gpush("effects_off", fx(&cfg.effects_off), fx(&g.effects_off), known);
    }
    for sw in &p.switches {
        let Some(known) = crate::switches::find(&sw.name) else {
            dropped.push(tf!("{} (fora do catálogo)", "{} (not in the catalog)", sw.name));
            continue;
        };
        let v = sw.value.trim();
        let ok = match known.kind.as_str() {
            "onoff" => v == "0" || v == "1",
            "number" => v.parse::<f64>().is_ok(),
            _ => !v.contains(['\r', '\n']),
        };
        if !ok {
            dropped.push(tf!("{} = {v} (valor inválido)", "{} = {v} (invalid value)", sw.name));
            continue;
        }
        let current = cfg.overrides.get(&sw.name).cloned().unwrap_or_default();
        if current != v {
            items.push(Item { key: sw.name.clone(), current, proposed: v.to_string(), reason: sw.reason.clone(), risky: known.experimental, checked: !known.experimental });
        }
    }
    (items, dropped)
}

/// The ticked items applied to the settings.
pub fn apply(items: &[Item], cfg: &mut Config) {
    for it in items.iter().filter(|i| i.checked) {
        let on = it.proposed == "1";
        match it.key.as_str() {
            "console" => cfg.console = it.proposed.clone(),
            "dlss" => cfg.dlss = it.proposed.clone(),
            "framegen" => cfg.framegen = it.proposed.clone(),
            "ray_tracing" => cfg.ray_tracing = on,
            "mip_drop" => cfg.mip_drop = it.proposed.clone(),
            "residency" => cfg.residency_off = it.proposed != "on",
            "keyboard_mouse" => cfg.mnk = on,
            "anisotropy" => cfg.anisotropy = it.proposed.clone(),
            "fps_limit" => cfg.fps_limit = it.proposed.clone(),
            "vsync" => cfg.vsync = on,
            "effects_off" => cfg.effects_off = crate::graphics::tidy(&it.proposed.split(',').filter(|k| !k.is_empty()).map(String::from).collect::<Vec<_>>()),
            // empty = the default: the override goes (undo of a switch that was not set)
            name if it.proposed.is_empty() => {
                cfg.overrides.remove(name);
            }
            name => {
                cfg.overrides.insert(name.to_string(), it.proposed.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer() -> Value {
        json!({
            "summary": "Leve.",
            "settings": { "console": "series-s", "dlss": "performance", "framegen": "0", "ray_tracing": false, "mip_drop": "1", "residency": "off", "keyboard_mouse": true },
            "reasons": { "console": "8 GB", "dlss": "VRAM", "framegen": "RAM", "ray_tracing": "x", "mip_drop": "x", "residency": "x", "keyboard_mouse": "sem controle" },
            "switches": [{ "name": "VICTORY_LIST_VIEWS", "value": "0", "reason": "r" }],
            "warnings": []
        })
    }

    #[test]
    fn graphics_items_are_checked_and_applied() {
        let mut v = answer();
        v["graphics"] = json!({ "anisotropy": "8", "fps_limit": "", "vsync": false, "effects_off": ["rtshadow", "ao"], "reason": "Sem ray tracing." });
        let p: Proposal = serde_json::from_value(v).unwrap();
        let mut cfg = Config { console: "series-s".into(), dlss: "performance".into(), framegen: "0".into(), mip_drop: "1".into(), residency_off: true, mnk: true, ..Config::default() };
        let (items, dropped) = validate(&p, &cfg, None);
        assert!(dropped.iter().all(|d| !d.starts_with("effects_off")), "{dropped:?}");
        let get = |k: &str| items.iter().find(|i| i.key == k).map(|i| (i.current.as_str(), i.proposed.as_str(), i.checked));
        assert_eq!(get("anisotropy"), Some(("", "8", true)));
        assert_eq!(get("effects_off"), Some(("", "ao,rtshadow", true)), "table order");
        assert_eq!(get("fps_limit"), None, "unchanged: no item");
        assert!(items.iter().filter(|i| ["anisotropy", "effects_off"].contains(&i.key.as_str())).all(|i| i.reason == "Sem ray tracing."));
        apply(&items, &mut cfg);
        assert_eq!((cfg.anisotropy.as_str(), cfg.effects_off.clone()), ("8", vec!["ao".to_string(), "rtshadow".to_string()]));
        // an effect outside the list drops the item; an older answer has no graphics at all
        let mut v = answer();
        v["graphics"] = json!({ "anisotropy": "", "fps_limit": "", "vsync": false, "effects_off": ["sunshadow"], "reason": "" });
        let (items, dropped) = validate(&serde_json::from_value(v).unwrap(), &Config::default(), None);
        assert!(items.iter().all(|i| i.key != "effects_off") && dropped.iter().any(|d| d.starts_with("effects_off")));
        let old: Proposal = serde_json::from_value(answer()).unwrap();
        assert!(old.graphics.is_none());
    }

    #[test]
    fn request_has_the_fields_and_none_of_the_forbidden_ones() {
        let user = json!({ "x": 1 });
        let (h, b) = messages_request("claude-opus-5-5", true, "pt-BR", &user);
        let hv = |k: &str| h.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str());
        assert_eq!(hv("anthropic-version"), Some(API_VERSION));
        assert_eq!(hv("anthropic-beta"), Some(FALLBACK_BETA));
        assert_eq!(b["model"], "claude-opus-5-5");
        assert_eq!(b["max_tokens"], 16000);
        assert_eq!(b["fallbacks"], "default");
        assert_eq!(b["output_config"]["effort"], "medium");
        assert_eq!(b["output_config"]["format"]["type"], "json_schema");
        assert_eq!(b["output_config"]["format"]["schema"]["additionalProperties"], false);
        assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
        assert!(b["system"][0]["text"].as_str().unwrap().contains("Brazilian Portuguese"));
        for forbidden in ["thinking", "temperature", "top_p", "top_k", "tool_choice"] {
            assert!(b.get(forbidden).is_none(), "{forbidden} must not be sent");
        }
        assert_eq!(b["messages"].as_array().unwrap().len(), 1);
        assert_eq!(b["messages"][0]["role"], "user", "no assistant prefill");
        let (h, b) = messages_request("claude-sonnet-5-5", false, "en", &user);
        assert!(h.iter().all(|(n, _)| *n != "anthropic-beta") && b.get("fallbacks").is_none(), "fallbacks off: no field, no beta");
        let (h, b) = messages_request("claude-haiku-5-5", true, "en", &user);
        assert!(h.iter().all(|(n, _)| *n != "anthropic-beta") && b.get("fallbacks").is_none(), "Haiku 5.5 has no server-side fallback");
        let req = schema();
        assert_eq!(req["required"], json!(["summary", "settings", "reasons", "switches", "warnings", "graphics"]));
        assert_eq!(req["properties"]["graphics"]["properties"]["effects_off"]["items"]["enum"], json!(["ao", "volbeams", "glare", "heathaze", "farshadow", "rtshadow", "waterlight"]), "server/app/schemas.py EFFECTS");        assert_eq!(test_request("claude-opus-5-5")["max_tokens"], 16);
    }

    #[test]
    fn responses() {
        let ok = json!({
            "model": "claude-opus-5-5", "stop_reason": "end_turn",
            "content": [
                { "type": "thinking", "thinking": "" },
                { "type": "fallback", "from": { "model": "a" }, "to": { "model": "b" } },
                { "type": "text", "text": answer().to_string() }
            ],
            "usage": { "input_tokens": 1000, "output_tokens": 500, "cache_read_input_tokens": 20000 }
        });
        let (p, u, m) = parse_messages(&ok.to_string()).unwrap();
        assert_eq!((p.settings.dlss.as_str(), p.switches.len(), m.as_str()), ("performance", 1, "claude-opus-5-5"));
        assert_eq!((u.input, u.output, u.cache_read), (1000, 500, 20000));
        assert!((u.cost("claude-opus-5-5") - (1000. * 4. + 20000. * 0.4 + 500. * 20.) / 1e6).abs() < 1e-9);
        let refusal = json!({ "stop_reason": "refusal", "stop_details": { "type": "refusal", "category": "cyber" }, "content": [] });
        assert_eq!(parse_messages(&refusal.to_string()).unwrap_err(), Failure::Refused);
        let long = json!({ "stop_reason": "max_tokens", "content": [{ "type": "text", "text": "{\"summ" }] });
        assert_eq!(parse_messages(&long.to_string()).unwrap_err(), Failure::TooLong);
        assert_eq!(failure(401, None, "{}", false), Failure::BadKey);
        assert_eq!(failure(429, Some("30"), "{}", false), Failure::RateLimited(Some(30)));
        assert_eq!(failure(429, Some("30"), "{\"error\":\"rate_limit\",\"scope\":\"install\"}", true), Failure::DailyLimit { network: false, secs: Some(30) });
        assert_eq!(failure(429, None, "{\"error\":\"rate_limit\",\"scope\":\"ip\"}", true), Failure::DailyLimit { network: true, secs: None });
        let t = failure(429, Some("22320"), "{\"error\":\"rate_limit\",\"scope\":\"install\"}", true).text(false);
        assert!(t.contains("deste PC") && t.contains("em 6 h 12 min"), "{t}");
        assert!(!Failure::DailyLimit { network: false, secs: None }.retry_helps());
        assert_eq!(hm(3600), "1 h");
        assert_eq!(hm(59), "1 min");
        assert_eq!(failure(503, None, "{\"error\":\"budget\"}", true), Failure::NoBudget);
        assert_eq!(failure(503, Some("60"), "{\"error\":\"upstream_rate_limited\"}", true), Failure::RateLimited(Some(60)));
        assert_eq!(failure(422, None, "{\"error\":\"refused\"}", true), Failure::Refused);
        assert!(matches!(failure(502, None, "{\"error\":\"bad_output\"}", true), Failure::Unavailable(_)));
        assert!(matches!(failure(504, None, "{\"error\":\"timeout\"}", true), Failure::Unavailable(_)));
        assert!(matches!(failure(403, None, "{\"error\":\"client\"}", true), Failure::Other(_)));
        assert_eq!(failure(529, None, "", false), Failure::Unavailable("HTTP 529".into()));
        assert!(matches!(failure(400, None, "{\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"bad field\"}}", false), Failure::Other(m) if m.contains("bad field")));
        let server: Proposal = serde_json::from_value(json!({ "model": "claude-opus-5-5", "cached": true, "summary": "s", "settings": answer()["settings"], "reasons": {}, "switches": [], "warnings": [] })).unwrap();
        assert_eq!(server.cached, Some(true));
    }

    #[test]
    fn validation_and_apply() {
        let mut p: Proposal = serde_json::from_value(answer()).unwrap();
        p.switches.push(SwitchProposal { name: "VICTORY_MADE_UP".into(), value: "1".into(), reason: String::new() });
        p.settings.mip_drop = "auto".into();
        let mut cfg = Config::default();
        cfg.dlss = "quality".into();
        cfg.mip_drop = "1".into();
        let (items, dropped) = validate(&p, &cfg, None);
        let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
        assert!(keys.contains(&"dlss") && keys.contains(&"mip_drop") && keys.contains(&"keyboard_mouse"));
        assert!(!keys.contains(&"console"), "unchanged settings are not listed");
        assert!(dropped.iter().any(|d| d.contains("VICTORY_MADE_UP")));
        let catalog_has_list_views = crate::switches::find("VICTORY_LIST_VIEWS").is_some();
        assert_eq!(keys.contains(&"VICTORY_LIST_VIEWS"), catalog_has_list_views);
        p.settings.dlss = "ultra".into();
        let (items2, dropped2) = validate(&p, &cfg, None);
        assert!(items2.iter().all(|i| i.key != "dlss") && dropped2.iter().any(|d| d.starts_with("dlss")), "enum values outside the schema are dropped");
        let mut items = items;
        items.iter_mut().filter(|i| i.key == "dlss").for_each(|i| i.checked = false);
        apply(&items, &mut cfg);
        assert_eq!(cfg.dlss, "quality", "unticked: not applied");
        assert_eq!(cfg.mip_drop, "auto");
        assert!(cfg.mnk && cfg.residency_off);
        // undo: each applied item back to its current value; a switch that was unset goes away
        let sw = Item { key: "VICTORY_THIN".into(), current: String::new(), proposed: "0".into(), reason: String::new(), risky: false, checked: true };
        apply(std::slice::from_ref(&sw), &mut cfg);
        assert_eq!(cfg.overrides.get("VICTORY_THIN").map(String::as_str), Some("0"));
        apply(&[Item { proposed: sw.current.clone(), ..sw }], &mut cfg);
        assert!(!cfg.overrides.contains_key("VICTORY_THIN"));
    }

    #[test]
    fn body_matches_the_server_contract() {
        use crate::exitreason::ExitReason;
        let mut hw = Hardware::default();
        hw.gpu.name = "NVIDIA GeForce RTX 4060".into();
        hw.gpu.vram_gb = 8.;
        hw.gpu.rtx_generation = 40;
        hw.windows.build = "22631.6199".into();
        hw.resizable_bar = "ligado".into();
        let mut cfg = Config { install_id: new_install_id(), framegen: "2".into(), ..Config::default() };
        cfg.overrides.insert("VICTORY_THIN".into(), "0".into());
        cfg.overrides.insert("VICTORY_MNK_BINDINGS".into(), "C:\\Users\\me\\bindings.ini".into());
        cfg.overrides.insert("VICTORY_LOG_FILE".into(), "/home/me/x.log".into());
        let reason = ExitReason { kind: "weird".into(), title: "Fechou".into(), detail: String::new(), line: None, exit_code: None };
        let run = Run { started: "28/11/2026 18:51".into(), started_unix: 0, seconds: 61, reason, fps: None, setup: String::new(), log: String::new() };
        let b = request_body(&cfg.install_id, "0.1.0", "en", &hw, &cfg, &[(run, Some("budget 6.1 GB at C:\\Users\\me\\x.log".into()))]);
        assert_eq!(b["lang"], "en");
        assert_eq!(b["hardware"]["windows_build"], "22631.6199");
        assert_eq!(b["hardware"]["rebar"], "on");
        assert_eq!(b["current"]["framegen"], "2");
        assert_eq!(b["current"]["residency"], "off");
        assert_eq!(b["current"]["mip_drop"], "auto");
        assert_eq!(b["current"]["overrides"], json!({ "VICTORY_THIN": "0" }), "values that look like paths never leave");
        assert_eq!(b["current"]["graphics"], json!({ "anisotropy": "", "fps_limit": "", "vsync": false, "effects_off": [] }));
        assert_eq!(b["history"][0]["exit_reason"], "unknown");
        assert_eq!(b["history"][0]["budget_line"], "budget 6.1 GB at <caminho>");
        for v in [&b["history"][0]["budget_line"], &b["hardware"]["gpu"]["name"]] {
            assert!(!looks_like_path(v.as_str().unwrap()));
        }
        assert!(looks_like_path("D:/x") && looks_like_path("%USERPROFILE%") && looks_like_path("a ~/b") && looks_like_path("x /a/b"));
        assert!(!looks_like_path("1.5 GB / 8 GB") && !looks_like_path("<repo>") && !looks_like_path("50%"));
    }

    /// A local stand-in for the server: answers each connection with the next canned response
    /// and records the requests.
    fn mock(responses: Vec<String>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for resp in responses {
                let Ok((mut s, _)) = l.accept() else { return };
                let mut buf = vec![0u8; 65536];
                let mut req = Vec::new();
                loop {
                    let n = s.read(&mut buf).unwrap_or(0);
                    req.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&req).to_string();
                    if let Some(h) = text.find("\r\n\r\n") {
                        let len = text[..h].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                        if req.len() >= h + 4 + len || n == 0 {
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                log.lock().unwrap().push(String::from_utf8_lossy(&req).to_string());
                let _ = s.write_all(resp.as_bytes());
            }
        });
        (url, seen)
    }

    fn http(status: &str, body: &str) -> String {
        format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len())
    }

    #[test]
    fn server_path_against_a_mock() {
        let mut ok = answer();
        ok["model"] = json!("claude-opus-5-5");
        ok["cached"] = json!(false);
        // a 502 first: retried once, then the answer
        let (url, seen) = mock(vec![http("502 Bad Gateway", "{\"error\":\"upstream\"}"), http("200 OK", &ok.to_string())]);
        let a = ask_server(&url, "0.1.0", &json!({ "x": 1 })).unwrap();
        assert_eq!((a.model.as_str(), a.proposal.settings.dlss.as_str()), ("claude-opus-5-5", "performance"));
        let reqs = seen.lock().unwrap().clone();
        assert_eq!(reqs.len(), 2);
        assert!(reqs[1].starts_with("POST /v1/recommend "));
        assert!(reqs[1].to_ascii_lowercase().contains("x-project-alpha: 0.1.0"));
        // the budget is out: no retry, the rules stay
        let (url, seen) = mock(vec![http("503 Service Unavailable", "{\"error\":\"budget\"}")]);
        assert_eq!(ask_server(&url, "0.1.0", &json!({})).err(), Some(Failure::NoBudget));
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (url, _) = mock(vec![http("429 Too Many Requests", "{\"error\":\"rate_limit\",\"scope\":\"install\"}")]);
        assert_eq!(ask_server(&url, "0.1.0", &json!({})).err(), Some(Failure::DailyLimit { network: false, secs: None }));
        // nobody listening: unavailable after the retry
        assert!(matches!(ask_server("http://127.0.0.1:9", "0.1.0", &json!({})).err(), Some(Failure::Unavailable(_))));
    }

    #[test]
    fn keys_and_ids() {
        for s in ["", "a", "ab", "abc", "sk-ant-api03-xyz_123"] {
            assert_eq!(unb64(&b64(s.as_bytes())).unwrap(), s.as_bytes());
        }
        assert_eq!(b64(b"Man"), "TWFu");
        let sealed = seal_key("sk-ant-test").unwrap();
        assert!(!sealed.contains("sk-ant"));
        assert_eq!(open_key(&sealed).as_deref(), Some("sk-ant-test"));
        let id = new_install_id();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
    }
}
