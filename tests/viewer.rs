//! The read-only viewer (`cinnabar serve`, K51): the gallery, an asset page, the sittings index and
//! a log tail, over a real socket on an ephemeral port, with the Host check and no writes.

mod common;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use cinnabar::palette::Palette;
use cinnabar::web::{Viewer, app};
use common::{PALETTE, run_script, scratch};

/// A viewer running on a loopback ephemeral port until this value is dropped.
struct Serving {
    addr: String,
    _rt: tokio::runtime::Runtime,
}

fn serve(dir: &Path, allow_hosts: Vec<String>) -> Serving {
    serve_dirs(dir.join("assets"), dir.join("logs"), allow_hosts)
}

fn serve_dirs(assets: PathBuf, logs: PathBuf, allow_hosts: Vec<String>) -> Serving {
    let palette = Palette::load(Path::new(PALETTE)).unwrap();
    let viewer = Viewer::new(assets, logs, palette, allow_hosts);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let listener =
        rt.block_on(async { tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap() });
    let addr = listener.local_addr().unwrap().to_string();
    rt.spawn(async move {
        let _ = axum::serve(listener, app(viewer)).await;
    });
    Serving { addr, _rt: rt }
}

/// Publish one 16x16 prop through a real scripted sitting and put its log in `logs/`.
fn world(name: &str) -> PathBuf {
    let dir = scratch(name);
    let script = r#"{"sitting":"s-viewer-01","persona":"sprite-painter","brief":"a viewer test crate","brief_id":"viewer",
        "canvas":{"width":16,"height":16},"kind":"prop","ground":["ground"],
        "steps":[
          {"calls":[{"tool":"rect","args":{"x":0,"y":0,"w":16,"h":16,"c":"clay_4"}}]},
          {"calls":[{"tool":"publish","args":{"name":"viewer-prop"}},{"tool":"done","args":{}}]}
        ]}"#;
    let (ran, log, _) = run_script(&dir, "s-viewer-01", script, true);
    assert_eq!(ran.code, 0, "{}\n{}", ran.stdout, ran.stderr);
    fs::create_dir_all(dir.join("logs")).unwrap();
    fs::copy(&log, dir.join("logs/s-viewer-01.jsonl")).unwrap();
    dir
}

fn request(addr: &str, method: &str, path: &str, host: &str) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let split = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a response has headers and a body");
    let head = String::from_utf8_lossy(&response[..split]).into_owned();
    let status: u16 = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (status, response[split + 4..].to_vec())
}

fn get_text(addr: &str, path: &str, host: &str) -> (u16, String) {
    let (status, body) = request(addr, "GET", path, host);
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[test]
fn the_gallery_lists_every_asset_with_its_checks_and_a_link_to_sittings() {
    let dir = world("viewer-gallery");
    let serving = serve(&dir, vec![]);
    let (status, body) = get_text(&serving.addr, "/", "localhost:8898");
    assert_eq!(status, 200);
    for expected in [
        "viewer-prop",
        "/assets/viewer-prop/viewer-prop.png",
        "C1",
        "palette conformance",
        "prop",
        "16×16",
        "/sittings",
        "read-only",
        "1 published",
        "passing the gate",
        "scripted",
        "All together, 4× on the ground",
    ] {
        assert!(
            body.contains(expected),
            "the gallery lacks {expected:?}:\n{body}"
        );
    }
}

#[test]
fn healthz_answers_for_any_host_but_everything_else_checks_the_host() {
    let dir = world("viewer-host");
    let serving = serve(&dir, vec!["cinnabar.example.ts.net".into()]);

    let (status, body) = get_text(&serving.addr, "/healthz", "evil.example");
    assert_eq!(status, 200, "healthz is exempt");
    let health: serde_json::Value = serde_json::from_str(&body).expect("healthz answers JSON");
    assert_eq!(health["status"], "ok");
    assert_eq!(health["version"], cinnabar::version::VERSION);

    let (status, _) = get_text(&serving.addr, "/", "evil.example");
    assert_eq!(status, 403, "a foreign Host is refused");
    let (status, _) = get_text(&serving.addr, "/sittings", "evil.example");
    assert_eq!(status, 403);
    let (status, _) = get_text(&serving.addr, "/assets/viewer-prop", "evil.example");
    assert_eq!(status, 403);

    let (status, _) = get_text(&serving.addr, "/", "localhost:8898");
    assert_eq!(status, 200, "loopback is always allowed");
    let (status, _) = get_text(&serving.addr, "/", "127.0.0.1:8898");
    assert_eq!(status, 200);
    let (status, _) = get_text(&serving.addr, "/", "cinnabar.example.ts.net");
    assert_eq!(status, 200, "--allow-host lets the tailnet name through");
}

#[test]
fn an_asset_page_shows_its_checks_provenance_and_png() {
    let dir = world("viewer-asset");
    let serving = serve(&dir, vec![]);

    let (status, body) = get_text(&serving.addr, "/assets/viewer-prop", "127.0.0.1");
    assert_eq!(status, 200);
    for expected in [
        "viewer-prop",
        "Checks",
        "C1",
        "palette conformance",
        "Provenance",
        "manifest.json",
        "persona_hash",
        "scripted",
        "s-viewer-01",
        "sitting s-viewer-01 log",
    ] {
        assert!(
            body.contains(expected),
            "the asset page lacks {expected:?}:\n{body}"
        );
    }

    let (status, png) = request(
        &serving.addr,
        "GET",
        "/assets/viewer-prop/viewer-prop.png",
        "127.0.0.1",
    );
    assert_eq!(status, 200);
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G']), "the PNG bytes");

    let (status, _) = get_text(&serving.addr, "/assets/nope", "127.0.0.1");
    assert_eq!(status, 404);
    let (status, _) = get_text(&serving.addr, "/assets/viewer-prop/other.png", "127.0.0.1");
    assert_eq!(status, 404);
    // No traversal out of the asset library.
    for path in [
        "/assets/..%2Fpalettes/dusk-salvage.json",
        "/assets/../palettes/dusk-salvage.json",
        "/assets/viewer-prop/..%2F..%2Fpalettes/dusk-salvage.json",
    ] {
        let (status, _) = get_text(&serving.addr, path, "127.0.0.1");
        assert!(
            status == 404 || status == 400,
            "{path} answered {status}, expected 404"
        );
    }
}

#[test]
fn the_sittings_index_and_a_log_tail_read_the_jsonl() {
    let dir = world("viewer-sittings");
    let serving = serve(&dir, vec![]);

    let (status, body) = get_text(&serving.addr, "/sittings", "localhost");
    assert_eq!(status, 200);
    for expected in [
        "s-viewer-01",
        "/sittings/s-viewer-01",
        "scripted",
        "passed",
        "viewer-prop",
    ] {
        assert!(
            body.contains(expected),
            "the sittings index lacks {expected:?}:\n{body}"
        );
    }

    let (status, body) = get_text(&serving.addr, "/sittings/s-viewer-01", "localhost");
    assert_eq!(status, 200);
    for expected in [
        "sitting.start",
        "step",
        "op",
        "rect",
        "publish",
        "viewer-prop",
        "done",
        "sitting.end",
        "passed",
    ] {
        assert!(
            body.contains(expected),
            "the log page lacks {expected:?}:\n{body}"
        );
    }

    // ?lines=1 shows only the last event.
    let (status, body) = get_text(&serving.addr, "/sittings/s-viewer-01?lines=1", "localhost");
    assert_eq!(status, 200);
    assert!(body.contains("sitting.end"), "{body}");
    assert!(
        !body.contains("sitting.start"),
        "a tail of one event should not include the first:\n{body}"
    );

    let (status, _) = get_text(&serving.addr, "/sittings/nope", "localhost");
    assert_eq!(status, 404);
    let (status, _) = get_text(
        &serving.addr,
        "/sittings/..%2F..%2Fetc%2Fpasswd",
        "localhost",
    );
    assert_eq!(status, 404);
}

#[test]
fn a_missing_logs_folder_is_an_empty_sittings_page_not_an_error() {
    let dir = world("viewer-no-logs");
    let serving = serve_dirs(dir.join("assets"), dir.join("no-such-logs"), vec![]);
    let (status, body) = get_text(&serving.addr, "/sittings", "localhost");
    assert_eq!(status, 200);
    assert!(body.contains("0 logs"), "{body}");
}

#[test]
fn the_viewer_takes_no_writes() {
    let dir = world("viewer-readonly");
    let serving = serve(&dir, vec![]);
    for (method, path) in [
        ("POST", "/"),
        ("PUT", "/assets/viewer-prop"),
        ("DELETE", "/sittings/s-viewer-01"),
        ("POST", "/sittings/s-viewer-01"),
    ] {
        let (status, _) = request(&serving.addr, method, path, "localhost");
        assert_eq!(status, 405, "{method} {path} should not be a route");
    }
}
