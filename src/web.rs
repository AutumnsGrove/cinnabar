//! The viewer: a read-only web surface for the asset library and the sitting logs (K51).
//!
//! v1 is read-only and git-pulled: the box serves what is in `assets/` and `data/`, assets
//! arrive by `git pull`, and nothing here writes, runs a sitting or takes a note. It binds
//! loopback only (K28) and `tailscale serve` puts it on the tailnet; a request whose `Host` is
//! not loopback or a name passed with `--allow-host` is refused (O7, DEPLOY.md). `/healthz` is
//! exempt so the container probe and the host's front door can reach it.
//!
//! The pages are server-rendered HTML with inline CSS and no JavaScript. The read-only viewer
//! needs no build step and no SvelteKit; that waits for a surface that actually needs JS.

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use serde::{Deserialize, Serialize};

use crate::assets;
use crate::date;
use crate::error::{Error, Result};
use crate::gate;
use crate::log::{self, Body, Event};
use crate::manifest::{Author, Manifest};
use crate::palette::Palette;
use crate::render;

/// Where the viewer reads from and what it answers to.
#[derive(Clone)]
pub struct Viewer {
    assets: PathBuf,
    logs: PathBuf,
    palette: Arc<Palette>,
    allow_hosts: Vec<String>,
}

impl Viewer {
    pub fn new(assets: PathBuf, logs: PathBuf, palette: Palette, allow_hosts: Vec<String>) -> Self {
        Viewer {
            assets,
            logs,
            palette: Arc::new(palette),
            allow_hosts,
        }
    }

    /// Loopback always; a tailnet name only when it was passed with `--allow-host`, so no
    /// hostname is ever written into the repo (DEPLOY.md).
    fn host_allowed(&self, host: &str) -> bool {
        let name = host_name(host);
        if name.eq_ignore_ascii_case("localhost") || name == "127.0.0.1" || name == "[::1]" {
            return true;
        }
        self.allow_hosts
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(name))
    }
}

/// The host name without its port: `[::1]:8898` → `[::1]`, `cinnabar.ts.net:8898` → `cinnabar.ts.net`.
fn host_name(host: &str) -> &str {
    let host = host.trim();
    if let Some(rest) = host.strip_prefix('[') {
        match rest.find(']') {
            Some(end) => &host[..end + 2],
            None => host,
        }
    } else {
        host.split(':').next().unwrap_or(host)
    }
}

pub struct ServeArgs {
    /// `host:port` to listen on. Loopback by default; never `0.0.0.0` (DEPLOY.md).
    pub bind: String,
    pub assets: PathBuf,
    pub logs: PathBuf,
    pub palette: PathBuf,
    /// Host names to answer besides loopback, e.g. the tailnet name `tailscale serve` sends.
    pub allow_hosts: Vec<String>,
}

/// Run the viewer until interrupted. Prints where it is listening first, so a test or a person
/// can see it came up.
pub fn serve(args: &ServeArgs) -> Result<()> {
    let palette = Palette::load(&args.palette)?;
    let published = assets::list(&args.assets)
        .map(|list| list.len())
        .unwrap_or(0);
    let viewer = Viewer::new(
        args.assets.clone(),
        args.logs.clone(),
        palette,
        args.allow_hosts.clone(),
    );
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| Error::Script(format!("cannot start the server runtime: {e}")))?;
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind(&args.bind))
        .map_err(|e| Error::io(format!("cannot bind {}", args.bind), e))?;
    let local = listener
        .local_addr()
        .map(|addr| addr.to_string())
        .unwrap_or_else(|_| args.bind.clone());
    println!("listening: http://{local}");
    println!("assets: {} ({published} published)", args.assets.display());
    println!("logs: {}", args.logs.display());
    println!(
        "allowed hosts: loopback{}",
        if args.allow_hosts.is_empty() {
            String::new()
        } else {
            format!(", {}", args.allow_hosts.join(", "))
        }
    );
    runtime
        .block_on(async move { axum::serve(listener, app(viewer)).await })
        .map_err(|e| Error::Script(format!("the server stopped: {e}")))
}

/// The routes, as a value, so a test can bind it on an ephemeral port.
pub fn app(viewer: Viewer) -> Router {
    Router::new()
        .route("/", get(gallery))
        .route("/healthz", get(healthz))
        .route("/assets/{id}", get(asset_page))
        .route("/assets/{id}/{file}", get(asset_file))
        .route("/sittings", get(sittings))
        .route("/sittings/{name}", get(sitting))
        .layer(middleware::from_fn_with_state(viewer.clone(), host_guard))
        .with_state(viewer)
}

/// Refuse a request whose `Host` is neither loopback nor an allowed name. `/healthz` is exempt
/// so the container probe and the host's front door can reach it (DEPLOY.md).
async fn host_guard(State(viewer): State<Viewer>, req: Request, next: Next) -> Response {
    if req.uri().path() == "/healthz" {
        return next.run(req).await;
    }
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if viewer.host_allowed(host) {
        next.run(req).await
    } else {
        plain(StatusCode::FORBIDDEN, "host not allowed\n")
    }
}

/// The one shape an outside monitor parses, so the two fields are a struct and not a hand-built
/// string: both are always present, in this order. It is liveness, not readiness — it never waits
/// on a sitting, so the tile does not flap for the length of one (DEPLOY.md).
#[derive(Serialize)]
struct Health {
    status: &'static str,
    version: &'static str,
}

async fn healthz() -> Response {
    let health = Health {
        status: "ok",
        version: crate::version::VERSION,
    };
    let body = match serde_json::to_string(&health) {
        Ok(body) => body,
        // A struct of two strings cannot fail to encode; this keeps the handler total anyway.
        Err(_) => return plain(StatusCode::INTERNAL_SERVER_ERROR, "cannot encode health\n"),
    };
    let mut response = Response::new(axum::body::Body::from(body));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn gallery(State(viewer): State<Viewer>) -> Response {
    match assets::list(&viewer.assets) {
        Ok(manifests) => Html(gallery_page(&viewer, &manifests)).into_response(),
        Err(e) => plain(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e}\n")),
    }
}

async fn asset_page(State(viewer): State<Viewer>, Path(id): Path<String>) -> Response {
    if !assets::valid_id(&id) {
        return not_found("no such asset");
    }
    match assets::manifest(&viewer.assets, &id) {
        Ok(manifest) => Html(asset_html(&viewer, &manifest)).into_response(),
        Err(_) => not_found("no such asset"),
    }
}

async fn asset_file(
    State(viewer): State<Viewer>,
    Path((id, file)): Path<(String, String)>,
) -> Response {
    if !assets::valid_id(&id) || file != format!("{id}.png") {
        return not_found("no such file");
    }
    let path = viewer.assets.join(&id).join(&file);
    match std::fs::read(&path) {
        Ok(bytes) => ([(header::CONTENT_TYPE, "image/png")], bytes).into_response(),
        Err(_) => not_found("no such file"),
    }
}

async fn sittings(State(viewer): State<Viewer>) -> Response {
    let mut rows: Vec<LogRow> = Vec::new();
    match std::fs::read_dir(&viewer.logs) {
        Ok(entries) => {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".jsonl")) else {
                    continue;
                };
                if !assets::valid_id(stem) {
                    continue;
                }
                match std::fs::read_to_string(entry.path()) {
                    Ok(text) => rows.push(summarize(stem, &text)),
                    Err(e) => rows.push(LogRow {
                        name: stem.to_string(),
                        error: Some(e.to_string()),
                        ..LogRow::default()
                    }),
                }
            }
        }
        // No logs yet is an empty page, not an error: a fresh checkout has none.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return plain(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e}\n")),
    }
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    Html(sittings_page(&viewer, &rows)).into_response()
}

#[derive(Deserialize)]
struct TailQuery {
    lines: Option<usize>,
}

/// How many log lines a sitting page shows by default, and the most it will show.
const TAIL_DEFAULT: usize = 200;
const TAIL_MAX: usize = 1000;

async fn sitting(
    State(viewer): State<Viewer>,
    Path(name): Path<String>,
    Query(query): Query<TailQuery>,
) -> Response {
    if !assets::valid_id(&name) {
        return not_found("no such sitting log");
    }
    let path = viewer.logs.join(format!("{name}.jsonl"));
    let Ok(text) = std::fs::read_to_string(&path) else {
        return not_found("no such sitting log");
    };
    let events = match log::read_events(&text) {
        Ok(events) => events,
        Err(e) => return plain(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e}\n")),
    };
    let lines = query.lines.unwrap_or(TAIL_DEFAULT).clamp(1, TAIL_MAX);
    Html(sitting_page(&viewer, &name, &events, lines)).into_response()
}

fn not_found(message: &str) -> Response {
    let body = page(
        "Cinnabar — not found",
        &format!(
            "<header class=\"top\"><h1>not found</h1></header><p class=\"kv\">{}</p><p><a href=\"/\">back to the assets</a></p>",
            esc(message)
        ),
    );
    (StatusCode::NOT_FOUND, Html(body)).into_response()
}

fn plain(status: StatusCode, body: &str) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        body.to_string(),
    )
        .into_response()
}

// ---- pages ---------------------------------------------------------------------------------

fn page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title}</title>\n<style>{CSS}</style>\n</head>\n<body>\n<div class=\"wrap\">\n\
         {body}\n</div>\n</body>\n</html>\n",
        title = esc(title),
    )
}

fn nav() -> &'static str {
    "<nav class=\"nav\"><a href=\"/\">assets</a> · <a href=\"/sittings\">sittings</a> · read-only</nav>"
}

fn esc(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn hex_of(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// A measured number, short enough for a chip: `0.051`, `0.1`, `0`.
fn num(value: f64) -> String {
    let text = format!("{value:.3}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn ground_hex(viewer: &Viewer, manifest: &Manifest) -> String {
    render::ground_colour(&viewer.palette, &manifest.ground)
        .map(hex_of)
        .unwrap_or_else(|_| "#322A24".to_string())
}

fn passed(manifest: &Manifest) -> bool {
    gate::failures(&manifest.checks).is_empty()
}

fn chip(id: &str, name: &str, ok: bool, measured: f64, detail: &str) -> String {
    let state = if ok { "pass" } else { "fail" };
    let title = if detail.is_empty() {
        String::new()
    } else {
        format!(" title=\"{}\"", esc(detail))
    };
    format!(
        "<span class=\"chip {state}\"{title}><b>{}</b> {} · {}</span>",
        esc(id),
        esc(name),
        esc(&num(measured))
    )
}

fn manifest_chips(manifest: &Manifest) -> String {
    manifest
        .checks
        .iter()
        .map(|c| chip(&c.id, &c.name, c.passed, c.measured, &c.detail))
        .collect()
}

fn author_line(author: &Author) -> String {
    let mut text = format!(
        "{} · {} · {} revision{}",
        author.tool,
        author.model,
        author.revisions,
        if author.revisions == 1 { "" } else { "s" }
    );
    if let Some(cost) = author.cost_usd {
        text.push_str(&format!(
            " · ${cost:.6} {}{}",
            author.cost_basis,
            if author.cost_basis == "list" {
                " (estimate)"
            } else {
                ""
            }
        ));
    }
    if !author.session_id.is_empty() {
        text.push_str(&format!(" · session {}", author.session_id));
    }
    text
}

fn card(viewer: &Viewer, m: &Manifest) -> String {
    let biggest = m.w.max(m.h).max(1);
    let scale = (240 / biggest).clamp(1, 8);
    let src = format!("/assets/{0}/{0}.png", m.id);
    let mut prov = format!(
        "sitting {} · model {} · persona {}<br>brief {} ({}) · ground {} · scale {}<br>palette {} v{} · {}",
        esc(&m.sitting),
        esc(&m.model),
        esc(&m.persona),
        esc(&m.brief),
        esc(&m.brief_hash.chars().take(12).collect::<String>()),
        esc(&if m.ground.is_empty() {
            "—".to_string()
        } else {
            m.ground.join(", ")
        }),
        m.scale,
        esc(&m.palette),
        m.palette_version,
        esc(&m.date),
    );
    if let Some(author) = &m.author {
        prov.push_str(&format!("<br>author {}", esc(&author_line(author))));
    }
    format!(
        "<article class=\"card\">\n\
         <a class=\"stage\" style=\"background:{ground}\" href=\"/assets/{id}\">\
         <img class=\"big\" src=\"{src}\" width=\"{bw}\" height=\"{bh}\" alt=\"{id} at {scale}x\"></a>\n\
         <div class=\"meta\">\n\
         <div class=\"titlerow\"><h3><a href=\"/assets/{id}\">{id}</a></h3>\
         <span class=\"kind\">{kind} · {w}×{h}</span></div>\n\
         <div class=\"onetrue\"><img class=\"tiny\" src=\"{src}\" width=\"{w}\" height=\"{h}\" alt=\"{id} at 1:1\" style=\"background:{ground}\"><span>1:1 on its ground</span></div>\n\
         <div class=\"chips\">{chips}</div>\n\
         <p class=\"prov\">{prov}</p>\n\
         </div>\n\
         </article>",
        ground = esc(&ground_hex(viewer, m)),
        id = esc(&m.id),
        bw = m.w * scale,
        bh = m.h * scale,
        kind = esc(&m.kind),
        w = m.w,
        h = m.h,
        chips = manifest_chips(m),
        prov = prov,
    )
}

fn gallery_page(viewer: &Viewer, manifests: &[Manifest]) -> String {
    let nav = nav();
    let count = manifests.len();
    let passing = manifests.iter().filter(|m| passed(m)).count();
    let mut models: Vec<String> = manifests.iter().map(|m| m.model.clone()).collect();
    models.sort();
    models.dedup();
    let date = manifests
        .iter()
        .map(|m| m.date.as_str())
        .max()
        .unwrap_or("");

    let lineup: String = manifests
        .iter()
        .map(|m| {
            let src = format!("/assets/{0}/{0}.png", m.id);
            format!(
                "<div class=\"litem\"><div class=\"lart\" style=\"height:{}px\">\
                 <img src=\"{src}\" width=\"{}\" height=\"{}\" alt=\"{id}\"></div>\
                 <span>{id}</span></div>",
                m.h * 4,
                m.w * 4,
                m.h * 4,
                id = esc(&m.id),
            )
        })
        .collect();

    let kinds_order = ["actor", "prop", "structure", "micro", "map"];
    let mut kinds: Vec<String> = kinds_order
        .iter()
        .filter(|k| manifests.iter().any(|m| m.kind == **k))
        .map(|k| k.to_string())
        .collect();
    let mut others: Vec<String> = manifests
        .iter()
        .map(|m| m.kind.clone())
        .filter(|k| !kinds_order.contains(&k.as_str()))
        .collect();
    others.sort();
    others.dedup();
    kinds.extend(others);

    let mut sections = String::new();
    for kind in &kinds {
        let mut group: Vec<&Manifest> = manifests.iter().filter(|m| &m.kind == kind).collect();
        group.sort_by(|a, b| a.id.cmp(&b.id));
        let title = match kind.as_str() {
            "actor" => "Actors",
            "prop" => "Props",
            "structure" => "Structures",
            "micro" => "Micro",
            "map" => "Maps",
            other => other,
        };
        let cards: String = group
            .iter()
            .map(|m| card(viewer, m))
            .collect::<Vec<_>>()
            .join("\n");
        sections.push_str(&format!(
            "<section><h2>{title} <span class=\"count\">{}</span></h2>\n<div class=\"grid\">\n{cards}\n</div></section>\n",
            group.len()
        ));
    }

    let body = format!(
        "<header class=\"top\">\n<h1>Cinnabar assets</h1>\n\
         <div class=\"sub\"><b>{palette} v{version}</b><br>{count} published · {passing} passing the gate · {date}<br>\
         models: {models}</div>\n</header>\n{nav}\n\
         <section class=\"lineup\"><h2>All together, 4× on the ground</h2><div class=\"row\">{lineup}</div></section>\n\
         {sections}\n\
         <footer>Read-only viewer, from <code>assets/*/manifest.json</code> and <code>data/*.jsonl</code>. \
         Each card's checks are the numbers the gate measured at publish time; a failing check is shown, never hidden. \
         Assets arrive by <code>git pull</code>.</footer>",
        palette = esc(&viewer.palette.name),
        version = viewer.palette.version,
        models = esc(&models.join(", ")),
    );
    page("Cinnabar — assets", &body)
}

fn asset_html(viewer: &Viewer, m: &Manifest) -> String {
    let nav = nav();
    let ground = ground_hex(viewer, m);
    let biggest = m.w.max(m.h).max(1);
    let scale = (240 / biggest).clamp(1, 8);
    let src = format!("/assets/{0}/{0}.png", m.id);

    let rows: String = m
        .checks
        .iter()
        .map(|c| {
            format!(
                "<tr><td>{}</td><td>{}</td><td class=\"{}\">{}</td><td>{}</td><td>{}</td></tr>",
                esc(&c.id),
                esc(&c.name),
                if c.passed { "pass" } else { "fail" },
                if c.passed { "pass" } else { "FAIL" },
                esc(&num(c.measured)),
                esc(&c.detail)
            )
        })
        .collect();

    let mut kv = vec![
        ("id", esc(&m.id)),
        ("kind", esc(&m.kind)),
        ("size", format!("{}×{}", m.w, m.h)),
        ("scale", m.scale.to_string()),
        ("ground", esc(&m.ground.join(", "))),
        (
            "palette",
            format!(
                "{} v{} ({})",
                esc(&m.palette),
                m.palette_version,
                esc(&m.palette_hash)
            ),
        ),
        ("sitting", esc(&m.sitting)),
        (
            "persona",
            format!("{} ({})", esc(&m.persona), esc(&m.persona_hash)),
        ),
        (
            "brief",
            format!("{} ({})", esc(&m.brief), esc(&m.brief_hash)),
        ),
        ("model", esc(&m.model)),
        ("date", esc(&m.date)),
    ];
    if let Some(author) = &m.author {
        kv.push(("author", esc(&author_line(author))));
    }
    let kv: String = kv
        .into_iter()
        .map(|(k, v)| format!("<div><dt>{k}</dt> <dd>{v}</dd></div>"))
        .collect();

    let manifest_json = serde_json::to_string_pretty(m).unwrap_or_default();
    let log_link = if viewer.logs.join(format!("{}.jsonl", m.sitting)).exists() {
        format!(
            "<p><a href=\"/sittings/{0}\">sitting {0} log</a></p>",
            esc(&m.sitting)
        )
    } else {
        String::new()
    };
    let verdict = if passed(m) {
        "<span class=\"chip pass\"><b>gate</b> all checks that apply passed</span>".to_string()
    } else {
        format!(
            "<span class=\"chip fail\"><b>gate</b> failing {}</span>",
            esc(&gate::failures(&m.checks).join(", "))
        )
    };

    let body = format!(
        "<header class=\"top\">\n<h1>{id}</h1>\n\
         <div class=\"sub\"><b>{kind}</b> · {w}×{h} · scale {scale}<br>{verdict}</div>\n</header>\n{nav}\n\
         <div class=\"detail\">\n\
         <div class=\"stage detail-stage\" style=\"background:{ground}\">\
         <img class=\"big\" src=\"{src}\" width=\"{bw}\" height=\"{bh}\" alt=\"{id} at {scale}x\"></div>\n\
         <div class=\"onetrue\"><img class=\"tiny\" src=\"{src}\" width=\"{w}\" height=\"{h}\" alt=\"{id} at 1:1\" style=\"background:{ground}\"><span>1:1 on its ground</span></div>\n\
         <h2>Checks</h2>\n<table class=\"checks\"><thead><tr><th>check</th><th>name</th><th>verdict</th><th>measured</th><th>detail</th></tr></thead>\
         <tbody>{rows}</tbody></table>\n\
         <h2>Provenance</h2>\n<dl class=\"kv\">{kv}</dl>\n{log_link}\n\
         <details><summary>manifest.json</summary><pre>{manifest_json}</pre></details>\n\
         </div>",
        id = esc(&m.id),
        kind = esc(&m.kind),
        w = m.w,
        h = m.h,
        bw = m.w * scale,
        bh = m.h * scale,
        manifest_json = esc(&manifest_json),
    );
    page(&format!("Cinnabar — {}", m.id), &body)
}

/// One row of the sittings index, read from the log's own events.
#[derive(Debug, Default)]
struct LogRow {
    name: String,
    sitting: String,
    model: String,
    events: usize,
    steps: u32,
    ended: Option<(String, bool, Vec<String>)>,
    published: Vec<String>,
    error: Option<String>,
}

fn summarize(name: &str, text: &str) -> LogRow {
    let mut row = LogRow {
        name: name.to_string(),
        ..LogRow::default()
    };
    let events = match log::read_events(text) {
        Ok(events) => events,
        Err(e) => {
            row.error = Some(e.to_string());
            return row;
        }
    };
    row.events = events.len();
    for event in &events {
        match &event.body {
            Body::SittingStart { sitting, model, .. } => {
                row.sitting = sitting.clone();
                row.model = model.clone();
            }
            Body::Step { step, .. } => row.steps = row.steps.max(*step),
            Body::Publish { asset, .. } => row.published.push(asset.clone()),
            Body::SittingEnd {
                reason,
                passed,
                failures,
                ..
            } => row.ended = Some((reason.clone(), *passed, failures.clone())),
            _ => {}
        }
    }
    row
}

fn sittings_page(viewer: &Viewer, rows: &[LogRow]) -> String {
    let nav = nav();
    let mut table = String::new();
    for row in rows {
        let link = format!("<a href=\"/sittings/{0}\">{0}</a>", esc(&row.name));
        if let Some(error) = &row.error {
            table.push_str(&format!(
                "<tr><td>{link}</td><td colspan=\"6\" class=\"fail\">{}</td></tr>\n",
                esc(error)
            ));
            continue;
        }
        let ended = match &row.ended {
            Some((reason, passed, failures)) => {
                let mut text = format!(
                    "{} · {}",
                    esc(reason),
                    if *passed {
                        "passed".to_string()
                    } else {
                        "FAILED".to_string()
                    }
                );
                if !failures.is_empty() {
                    text.push_str(&format!(" · failing {}", esc(&failures.join(", "))));
                }
                text
            }
            None => "no sitting.end (failed or still running)".to_string(),
        };
        let state = match &row.ended {
            Some((_, true, _)) => "pass",
            Some((_, false, _)) => "fail",
            None => "fail",
        };
        table.push_str(&format!(
            "<tr><td>{link}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"{state}\">{ended}</td><td>{}</td></tr>\n",
            esc(&row.sitting),
            esc(&row.model),
            row.events,
            row.steps,
            esc(&row.published.join(", ")),
        ));
    }
    let body = format!(
        "<header class=\"top\">\n<h1>Sittings</h1>\n\
         <div class=\"sub\"><b>{}</b><br>{} log{}</div>\n</header>\n{nav}\n\
         <table class=\"checks\"><thead><tr><th>log</th><th>sitting</th><th>model</th><th>events</th><th>steps</th><th>ended</th><th>published</th></tr></thead>\
         <tbody>\n{table}</tbody></table>\n\
         <footer>Sitting logs from <code>{}</code>, summarised from the JSONL events themselves. \
         No <code>sitting.end</code> means the sitting failed or is still running (rule 3).</footer>",
        esc(&viewer.logs.display().to_string()),
        rows.len(),
        if rows.len() == 1 { "" } else { "s" },
        esc(&viewer.logs.display().to_string()),
    );
    page("Cinnabar — sittings", &body)
}

/// A readable one-line description of an event, for the log tail.
fn describe(event: &Event) -> (&'static str, String) {
    match &event.body {
        Body::SittingStart {
            sitting,
            persona,
            model,
            author,
            canvas,
            ground,
            kind,
            brief_id,
            ..
        } => {
            let mut text = format!(
                "{sitting} · persona {persona} · model {model} · {}×{}",
                canvas.width, canvas.height
            );
            if let Some(kind) = kind {
                text.push_str(&format!(" · {kind}"));
            }
            if !brief_id.is_empty() {
                text.push_str(&format!(" · brief {brief_id}"));
            }
            if !ground.is_empty() {
                text.push_str(&format!(" · ground {}", ground.join(", ")));
            }
            if let Some(author) = author {
                text.push_str(&format!(" · author {}", author_line(author)));
            }
            ("sitting.start", text)
        }
        Body::Step {
            step,
            prompt_hash,
            notes,
        } => {
            let notes = if notes.is_empty() {
                "no notes".to_string()
            } else {
                format!(
                    "notes {}",
                    notes
                        .iter()
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            (
                "step",
                format!("step {step} · prompt {} · {notes}", short(prompt_hash)),
            )
        }
        Body::Steer { note, text, step } => (
            "steer",
            format!("note {note} consumed at step {step}: {text}"),
        ),
        Body::Op {
            tool, args, digest, ..
        } => (
            "op",
            format!("{tool} {} → {}", compact(args), short(digest)),
        ),
        Body::Read {
            tool, args, images, ..
        } => {
            let images = if images.is_empty() {
                String::new()
            } else {
                format!(" · {}", images.join(", "))
            };
            ("read", format!("{tool} {}{images}", compact(args)))
        }
        Body::Undo { target } => ("undo", format!("undo → op seq {target}")),
        Body::Refused {
            tool,
            reason,
            detail,
        } => (
            "refused",
            format!(
                "{tool}: {reason}{}",
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(" ({detail})")
                }
            ),
        ),
        Body::EmptyStep { step, text } => ("empty_step", format!("step {step}: {text}")),
        Body::Usage { step, usage } => (
            "usage",
            format!(
                "step {step} · {} · {} in + {} out · {}",
                usage.model,
                usage.prompt_tokens,
                usage.completion_tokens,
                cost_text(usage.list_cost_usd.or(usage.estimated_usd))
            ),
        ),
        Body::Check {
            step,
            failures,
            results,
        } => {
            let mut text = format!(
                "step {step} · {}",
                if failures.is_empty() {
                    "all pass".to_string()
                } else {
                    format!("failing {}", failures.join(", "))
                }
            );
            for r in results.iter().filter(|r| !r.passed) {
                text.push_str(&format!(
                    " · {} {} {} ({})",
                    r.id, r.name, "FAIL", r.measured
                ));
                if !r.detail.is_empty() {
                    text.push_str(&format!(": {}", r.detail));
                }
            }
            ("check", text)
        }
        Body::Publish {
            asset,
            kind,
            failures,
            ..
        } => (
            "publish",
            format!(
                "{asset} ({kind}) · {}",
                if failures.is_empty() {
                    "all checks that apply passed".to_string()
                } else {
                    format!("failing {}", failures.join(", "))
                }
            ),
        ),
        Body::Note { text } => ("note", text.clone()),
        Body::Done { step } => ("done", format!("at step {step}")),
        Body::SittingEnd {
            reason,
            steps,
            passed,
            failures,
            cost,
            ..
        } => {
            let mut text = format!(
                "{reason} · {steps} steps · {}",
                if *passed { "passed" } else { "FAILED" }
            );
            if !failures.is_empty() {
                text.push_str(&format!(" · failing {}", failures.join(", ")));
            }
            if let Some(cost) = cost {
                text.push_str(&format!(
                    " · {} · {} in + {} out · {}",
                    cost.model,
                    cost.prompt_tokens,
                    cost.completion_tokens,
                    cost_text(cost.list_cost_usd.or(cost.estimated_usd))
                ));
            }
            ("sitting.end", text)
        }
    }
}

fn short(hash: &str) -> &str {
    &hash[..hash.len().min(12)]
}

fn compact(args: &serde_json::Value) -> String {
    let text = match args {
        serde_json::Value::Null => String::new(),
        other => serde_json::to_string(other).unwrap_or_default(),
    };
    if text.chars().count() > 120 {
        format!("{}…", text.chars().take(120).collect::<String>())
    } else {
        text
    }
}

fn cost_text(cost: Option<f64>) -> String {
    match cost {
        Some(cost) => format!("${cost:.6} list"),
        None => "cost not reported".to_string(),
    }
}

fn sitting_page(viewer: &Viewer, name: &str, events: &[Event], lines: usize) -> String {
    let nav = nav();
    let start = events.len().saturating_sub(lines);
    let tail = &events[start..];
    let rows: String = tail
        .iter()
        .map(|event| {
            let (kind, text) = describe(event);
            let end = matches!(event.body, Body::SittingEnd { .. });
            format!(
                "<li{}><span class=\"seq\">#{}</span><span class=\"when\">{}</span><span class=\"kind\">{}</span><span class=\"text\">{}</span></li>\n",
                if end { " class=\"end\"" } else { "" },
                event.seq,
                esc(&date::iso_datetime(event.t)),
                esc(kind),
                esc(&text),
            )
        })
        .collect();
    let raw: String = tail
        .iter()
        .map(|event| serde_json::to_string(event).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n");
    let row = summarize(
        name,
        &std::fs::read_to_string(viewer.logs.join(format!("{name}.jsonl"))).unwrap_or_default(),
    );
    let ended = match &row.ended {
        Some((reason, passed, failures)) => {
            let mut text = format!(
                "{} · {}",
                esc(reason),
                if *passed { "passed" } else { "FAILED" }
            );
            if !failures.is_empty() {
                text.push_str(&format!(" · failing {}", esc(&failures.join(", "))));
            }
            text
        }
        None => "no sitting.end (failed or still running)".to_string(),
    };
    let links: String = [50usize, 200, 1000]
        .iter()
        .map(|n| {
            format!(
                "<a href=\"/sittings/{0}?lines={n}\">last {n}</a>",
                esc(name)
            )
        })
        .collect::<Vec<_>>()
        .join(" · ");
    let body = format!(
        "<header class=\"top\">\n<h1>{name}</h1>\n\
         <div class=\"sub\"><b>{sitting}</b> · model {model}<br>{ended}<br>{events} events · showing the last {shown} · UTC</div>\n</header>\n{nav}\n\
         <p class=\"kv\">{links} · <a href=\"/sittings\">all sittings</a></p>\n\
         <ol class=\"log\">\n{rows}</ol>\n\
         <details><summary>raw JSONL (the {shown} events shown)</summary><pre>{raw}</pre></details>\n\
         <footer>Sitting log <code>{file}</code>, read directly. Newest events are at the bottom.</footer>",
        name = esc(name),
        sitting = esc(&row.sitting),
        model = esc(&row.model),
        events = row.events,
        shown = tail.len(),
        file = esc(&format!("{name}.jsonl")),
        raw = esc(&raw),
    );
    page(&format!("Cinnabar — {name}"), &body)
}

const CSS: &str = r#"
:root {
  --night: #0B0E14; --deep: #151A24; --shadow: #232A38; --cool: #333D4E;
  --steel: #4A5568; --pale: #8C97A6; --bone: #C3CAD3; --warm: #E8E2D6;
  --amber: #D9A35E; --oxide: #7A4A3A; --rust: #9A5C42;
}
* { box-sizing: border-box; }
html { background: var(--night); }
body { margin: 0; color: var(--warm); font-family: ui-sans-serif, system-ui, -apple-system, "Helvetica Neue", sans-serif; background: var(--night); }
a { color: var(--amber); text-decoration: none; }
a:hover { text-decoration: underline; }
.wrap { max-width: 1280px; margin: 0 auto; padding: 48px 28px 80px; }
header.top { display: flex; align-items: baseline; justify-content: space-between; gap: 24px; flex-wrap: wrap; border-bottom: 1px solid var(--cool); padding-bottom: 22px; margin-bottom: 22px; }
h1 { font-family: Georgia, "Times New Roman", serif; font-weight: 400; font-size: 42px; margin: 0; letter-spacing: -0.01em; }
.sub { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--pale); line-height: 1.7; text-align: right; }
.sub b { color: var(--amber); font-weight: 500; }
h2 { font-family: Georgia, "Times New Roman", serif; font-weight: 400; font-size: 25px; margin: 44px 0 16px; color: var(--warm); }
h2 .count { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--pale); vertical-align: middle; }
.nav { margin: 0 0 28px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; color: var(--pale); }
.lineup { background: #322A24; border: 1px solid var(--cool); padding: 26px 22px 16px; }
.lineup h2 { margin: 0 0 14px; font-size: 20px; color: var(--bone); }
.lineup .row { display: flex; flex-wrap: wrap; align-items: flex-end; gap: 22px; }
.litem { display: flex; flex-direction: column; align-items: center; gap: 8px; }
.lart { display: flex; align-items: flex-end; }
.litem span { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10px; color: var(--bone); opacity: .75; }
img { image-rendering: pixelated; display: block; }
.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(360px, 1fr)); gap: 18px; }
.card { background: var(--deep); border: 1px solid var(--shadow); display: flex; flex-direction: column; }
.stage { display: flex; align-items: center; justify-content: center; min-height: 250px; padding: 16px; border-bottom: 1px solid var(--shadow); overflow: hidden; }
.detail-stage { min-height: 320px; border: 1px solid var(--shadow); }
.meta { padding: 14px 16px 16px; display: flex; flex-direction: column; gap: 10px; }
.titlerow { display: flex; align-items: baseline; justify-content: space-between; gap: 10px; }
h3 { margin: 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-weight: 600; font-size: 15px; color: var(--warm); }
h3 a { color: var(--warm); }
.kind { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10.5px; color: var(--pale); text-transform: uppercase; letter-spacing: .06em; }
.onetrue { display: flex; align-items: center; gap: 8px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10px; color: var(--pale); }
.onetrue .tiny { outline: 1px dashed var(--cool); }
.chips { display: flex; flex-wrap: wrap; gap: 5px; }
.chip { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10px; padding: 3px 6px; border: 1px solid var(--cool); color: var(--bone); }
.chip b { font-weight: 600; color: var(--warm); }
.chip.pass { border-color: var(--steel); }
.chip.fail { border-color: var(--rust); color: #f0c0a8; }
.prov { margin: 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 9.5px; line-height: 1.55; color: var(--pale); opacity: .85; }
.detail { display: flex; flex-direction: column; gap: 14px; }
table.checks { border-collapse: collapse; width: 100%; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; }
table.checks th, table.checks td { text-align: left; padding: 7px 10px; border-bottom: 1px solid var(--shadow); vertical-align: top; }
table.checks th { color: var(--pale); font-weight: 500; text-transform: uppercase; letter-spacing: .06em; font-size: 10px; }
.pass { color: var(--bone); }
.fail { color: #f0c0a8; }
dl.kv { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; line-height: 1.8; color: var(--bone); margin: 0; }
dl.kv dt { color: var(--pale); display: inline; }
dl.kv dd { display: inline; margin: 0 0 0 4px; word-break: break-word; }
pre { background: var(--deep); border: 1px solid var(--shadow); padding: 14px; overflow-x: auto; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; line-height: 1.55; color: var(--bone); }
ol.log { list-style: none; margin: 0; padding: 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; line-height: 1.6; border: 1px solid var(--shadow); }
ol.log li { padding: 6px 10px; border-bottom: 1px solid var(--shadow); display: flex; gap: 12px; flex-wrap: wrap; }
ol.log li.end { background: var(--deep); }
ol.log .seq { color: var(--steel); min-width: 46px; text-align: right; }
ol.log .when { color: var(--pale); min-width: 132px; }
ol.log .kind { color: var(--amber); min-width: 100px; text-transform: none; letter-spacing: 0; }
ol.log .text { color: var(--bone); word-break: break-word; flex: 1; min-width: 200px; }
details summary { cursor: pointer; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; color: var(--pale); margin: 12px 0 6px; }
footer { margin-top: 54px; border-top: 1px solid var(--cool); padding-top: 16px; font-size: 12px; line-height: 1.7; color: var(--pale); }
footer code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--bone); }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_name_drops_its_port_and_keeps_ipv6_brackets() {
        assert_eq!(host_name("localhost:8898"), "localhost");
        assert_eq!(host_name("127.0.0.1"), "127.0.0.1");
        assert_eq!(host_name("[::1]:8898"), "[::1]");
        assert_eq!(
            host_name("cinnabar.example.ts.net"),
            "cinnabar.example.ts.net"
        );
        assert_eq!(host_name(""), "");
    }

    #[test]
    fn loopback_is_always_allowed_and_other_hosts_only_when_named() {
        let viewer = Viewer::new(
            PathBuf::from("assets"),
            PathBuf::from("data"),
            Palette::load(std::path::Path::new("palettes/dusk-salvage.json")).unwrap(),
            vec!["cinnabar.example.ts.net".into()],
        );
        assert!(viewer.host_allowed("localhost:8898"));
        assert!(viewer.host_allowed("127.0.0.1:8898"));
        assert!(viewer.host_allowed("[::1]:8898"));
        assert!(viewer.host_allowed("cinnabar.example.ts.net"));
        assert!(viewer.host_allowed("CINNABAR.EXAMPLE.TS.NET:443"));
        assert!(!viewer.host_allowed("evil.example"));
        assert!(!viewer.host_allowed(""));
        assert!(!viewer.host_allowed("localhost.evil.example"));
    }

    #[test]
    fn escaping_covers_the_five_html_characters() {
        assert_eq!(
            esc("<a href=\"x\" & 'y'>"),
            "&lt;a href=&quot;x&quot; &amp; &#39;y&#39;&gt;"
        );
    }
}
