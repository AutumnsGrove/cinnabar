//! The post-install check, and the container's own health check (DEPLOY.md).
//!
//! `cinnabar doctor` answers questions a person cannot answer by looking at a green container: is the
//! bound address still loopback, does the palette load, is the asset library there, does the logs
//! folder exist, and is the key file private to its owner. It reports keys by presence, empty or
//! missing and never prints a value — the one place a key could leak is a check that echoes what it
//! read, so nothing here reads the value at all beyond whether the line is blank.
//!
//! `cinnabar doctor --probe` is the other mode and the one the image's `HEALTHCHECK` runs: a
//! distroless image has no shell and no curl, so the binary asks the running viewer's `/healthz`
//! itself. It checks only that the server answers, because liveness must not wait on a sitting.
//!
//! Output is `  ok    …`, `  warn  …`, `  fail  …` lines, the same shape Sepia's doctor prints on the
//! box, so `docker compose exec cinnabar /cinnabar doctor` reads like every other service.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::assets;
use crate::error::Result;
use crate::palette::Palette;
use crate::provider::{KEY_VAR, default_env_file};

pub struct DoctorArgs {
    pub palette: PathBuf,
    pub assets: PathBuf,
    pub logs: PathBuf,
    /// The address the viewer binds; checked to be loopback, and where `--probe` connects.
    pub bind: String,
    /// The env file to check for the key, instead of `~/Cinnabar/.env`.
    pub env_file: Option<PathBuf>,
    /// Ask a running viewer's `/healthz` and stop there, instead of checking the installation's files.
    pub probe: bool,
}

/// Print one line per check. Returns whether everything passed; warnings do not fail the doctor.
pub fn doctor(args: &DoctorArgs) -> Result<bool> {
    let mut checks = Checks::default();
    if args.probe {
        println!("cinnabar doctor --probe");
        probe(&args.bind, &mut checks);
    } else {
        println!("cinnabar doctor");
        checks.ok(format!("version: {}", crate::version::VERSION));
        check_listener(&args.bind, &mut checks);
        check_palette(&args.palette, &mut checks);
        check_assets(&args.assets, &mut checks);
        check_logs(&args.logs, &mut checks);
        check_key(args.env_file.as_deref(), &mut checks);
    }
    if checks.failed {
        println!("doctor: something is wrong. Fix the fail lines above.");
    } else {
        println!("doctor: all checks passed.");
    }
    Ok(!checks.failed)
}

#[derive(Default)]
struct Checks {
    failed: bool,
}

impl Checks {
    fn ok(&mut self, line: impl AsRef<str>) {
        println!("  ok    {}", line.as_ref());
    }

    fn warn(&mut self, line: impl AsRef<str>) {
        println!("  warn  {}", line.as_ref());
    }

    fn fail(&mut self, line: impl AsRef<str>) {
        self.failed = true;
        println!("  fail  {}", line.as_ref());
    }
}

/// The viewer is loopback only; `tailscale serve` is the way in (DEPLOY.md). `0.0.0.0` is the one
/// value that must never pass, because it claims the interface `serve` wants.
fn check_listener(bind: &str, checks: &mut Checks) {
    let host = host_of(bind);
    let loopback = host == "localhost"
        || host == "::1"
        || host == "[::1]"
        || host.starts_with("127.")
        || host.is_empty();
    if loopback {
        checks.ok(format!("listener: {bind} (loopback)"));
    } else {
        checks.fail(format!(
            "listener: {bind} is not loopback; the viewer is loopback only, with tailscale serve in front"
        ));
    }
}

/// The host part of a `host:port` bind address, with IPv6 brackets kept.
fn host_of(bind: &str) -> &str {
    let bind = bind.trim();
    if bind.starts_with('[') {
        match bind.find(']') {
            Some(end) => &bind[..=end],
            None => bind,
        }
    } else {
        bind.rsplit_once(':').map_or(bind, |(host, _)| host)
    }
}

fn check_palette(path: &Path, checks: &mut Checks) {
    match Palette::load(path) {
        Ok(palette) => checks.ok(format!(
            "palette: {} v{}, {} colours, status {}, sha256 {} ({})",
            palette.name,
            palette.version,
            palette.len(),
            palette.status,
            &palette.hash[..12.min(palette.hash.len())],
            path.display()
        )),
        Err(e) => checks.fail(format!(
            "palette: {} could not be loaded: {e}",
            path.display()
        )),
    }
}

fn check_assets(dir: &Path, checks: &mut Checks) {
    match assets::list(dir) {
        Ok(list) => checks.ok(format!(
            "assets: {} published in {}",
            list.len(),
            dir.display()
        )),
        Err(e) => checks.fail(format!("assets: {} is not a library: {e}", dir.display())),
    }
}

fn check_logs(dir: &Path, checks: &mut Checks) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            checks.fail(format!("logs: {} could not be read: {e}", dir.display()));
            return;
        }
    };
    let count = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry.path().extension().is_some_and(|ext| ext == "jsonl") && entry.path().is_file()
        })
        .count();
    checks.ok(format!("logs: {count} logs in {}", dir.display()));
}

/// Report the key by presence, empty or missing, never by value. A missing key is a warning: the
/// viewer does not need one, only `cinnabar paint` does. A file readable by group or other is a
/// failure, because that is the one thing this check exists to catch.
fn check_key(env_file: Option<&Path>, checks: &mut Checks) {
    if let Ok(value) = std::env::var(KEY_VAR) {
        if value.trim().is_empty() {
            checks.warn(format!("key: {KEY_VAR} is empty in the environment"));
        } else {
            checks.ok(format!("key: present in the environment ({KEY_VAR})"));
        }
        return;
    }
    let path = match env_file.map(Path::to_path_buf).or_else(default_env_file) {
        Some(path) => path,
        None => {
            checks.warn(format!(
                "key: no {KEY_VAR} and no home directory to look for ~/Cinnabar/.env in"
            ));
            return;
        }
    };
    let meta = match std::fs::metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            checks.warn(format!(
                "key: no file at {} (only `cinnabar paint` needs one)",
                path.display()
            ));
            return;
        }
        Err(e) => {
            checks.fail(format!("key: {}: {e}", path.display()));
            return;
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let mode = meta.mode() & 0o777;
        if mode & 0o077 != 0 {
            checks.fail(format!(
                "key: {} mode {mode:04o} is readable by group or other; it must be 0600",
                path.display()
            ));
            return;
        }
        checks.ok(format!(
            "key: {} mode {mode:04o}, owner uid {}",
            path.display(),
            meta.uid()
        ));
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) => {
            checks.fail(format!("key: {} could not be read: {e}", path.display()));
            return;
        }
    };
    match line_for(&text, KEY_VAR) {
        Some(value) if value.trim().is_empty() => {
            checks.warn(format!("key: {KEY_VAR} is empty in {}", path.display()));
        }
        Some(_) => checks.ok(format!("key: {KEY_VAR} present in {}", path.display())),
        None => checks.warn(format!("key: {} has no {KEY_VAR} line", path.display())),
    }
}

/// The value after `KEY=` on its line, or `None` if the file does not name the key. The value is
/// only ever checked for emptiness, never printed.
fn line_for<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let line = line.trim();
        let (name, value) = line.split_once('=')?;
        (name.trim() == key).then_some(value)
    })
}

/// Ask a running viewer's `/healthz` over a plain loopback socket. One GET, bounded by timeouts,
/// and the whole reply is checked: a 200 whose JSON says `status: ok`.
fn probe(bind: &str, checks: &mut Checks) {
    let url = format!("http://{bind}/healthz");
    match probe_once(bind) {
        Ok(body) => checks.ok(format!("probe: {url} answered {body}")),
        Err(e) => checks.fail(format!("probe: {url}: {e}")),
    }
}

fn probe_once(bind: &str) -> std::result::Result<String, String> {
    let mut stream = TcpStream::connect(bind).map_err(|e| format!("cannot connect: {e}"))?;
    let timeout = Some(Duration::from_secs(5));
    stream
        .set_read_timeout(timeout)
        .map_err(|e| format!("cannot set a read timeout: {e}"))?;
    stream
        .set_write_timeout(timeout)
        .map_err(|e| format!("cannot set a write timeout: {e}"))?;
    write!(
        stream,
        "GET /healthz HTTP/1.1\r\nHost: {bind}\r\nConnection: close\r\n\r\n"
    )
    .map_err(|e| format!("cannot send the request: {e}"))?;
    let mut bytes = Vec::new();
    stream
        .read_to_end(&mut bytes)
        .map_err(|e| format!("no answer: {e}"))?;
    let reply = String::from_utf8_lossy(&bytes);
    let (head, body) = reply
        .split_once("\r\n\r\n")
        .ok_or("the reply is not an HTTP response")?;
    let status = head.lines().next().unwrap_or("");
    if !status.contains(" 200") {
        return Err(format!("health answered {}", status.trim()));
    }
    let body = body.trim();
    let json: serde_json::Value =
        serde_json::from_str(body).map_err(|_| format!("health is not JSON: {body}"))?;
    if json["status"] != "ok" {
        return Err(format!("health says status {}", json["status"]));
    }
    Ok(body.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_of_a_bind_address_keeps_ipv6_brackets() {
        assert_eq!(host_of("127.0.0.1:8898"), "127.0.0.1");
        assert_eq!(host_of("0.0.0.0:8898"), "0.0.0.0");
        assert_eq!(host_of("[::1]:8898"), "[::1]");
        assert_eq!(host_of("localhost:8898"), "localhost");
    }

    #[test]
    fn a_key_line_is_found_by_name_and_blank_counts_as_empty() {
        let text = "# comment\nOPENCODE_GO_API_KEY=abc\nOTHER=1\n";
        assert_eq!(line_for(text, KEY_VAR), Some("abc"));
        assert_eq!(line_for("OPENCODE_GO_API_KEY=\n", KEY_VAR), Some(""));
        assert_eq!(line_for("OTHER=1\n", KEY_VAR), None);
    }
}
