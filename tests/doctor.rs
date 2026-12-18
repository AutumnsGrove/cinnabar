//! `cinnabar doctor`: the post-install checks and the container's `--probe` health check (DEPLOY.md).
//!
//! Driven through the built binary, because the flags, the exit code and the printed lines are the
//! interface the deploy checklist and the Dockerfile's HEALTHCHECK rely on.

mod common;

use std::fs;
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use common::{PALETTE, Ran, s, scratch};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");
const SECRET: &str = "sk-do-not-print-me-1234";

/// Run doctor with the key variable removed from the environment, so a dev shell's key cannot
/// decide the test's result.
fn doctor(args: &[&str]) -> Ran {
    let out = Command::new(env!("CARGO_BIN_EXE_cinnabar"))
        .arg("doctor")
        .args(args)
        .env_remove("OPENCODE_GO_API_KEY")
        .output()
        .expect("the cinnabar binary should run");
    Ran {
        code: out.status.code().expect("exited normally"),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

/// A logs folder with one log in it, and a private env file holding a key line.
fn world(name: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let logs = dir.join("logs");
    fs::create_dir_all(&logs).unwrap();
    fs::write(logs.join("s-test-01.jsonl"), "{}\n").unwrap();
    let env = dir.join(".env");
    fs::write(&env, format!("OPENCODE_GO_API_KEY={SECRET}\n")).unwrap();
    fs::set_permissions(&env, fs::Permissions::from_mode(0o600)).unwrap();
    (logs, env)
}

/// A running `cinnabar serve` child, killed when the test ends.
struct Serving {
    child: Child,
    addr: String,
}

impl Drop for Serving {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn serve(assets: &str, logs: &Path) -> Serving {
    // Pick a free loopback port, let it go, and start the real binary on it.
    let addr = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().to_string()
    };
    let child = Command::new(env!("CARGO_BIN_EXE_cinnabar"))
        .args([
            "serve",
            "--bind",
            &addr,
            "--assets",
            assets,
            "--logs",
            s(logs),
            "--palette",
            PALETTE,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the viewer should start");
    let serving = Serving { child, addr };
    for _ in 0..80 {
        if TcpStream::connect(&serving.addr).is_ok() {
            return serving;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the viewer never listened on {}", serving.addr);
}

#[test]
fn doctor_passes_on_the_real_library_and_names_every_check() {
    let (logs, env) = world("doctor-pass");
    let ran = doctor(&[
        "--palette",
        PALETTE,
        "--assets",
        ASSETS,
        "--logs",
        s(&logs),
        "--env-file",
        s(&env),
    ]);
    assert_eq!(ran.code, 0, "{}\n{}", ran.stdout, ran.stderr);
    for name in [
        "version:",
        "listener:",
        "palette:",
        "assets:",
        "logs:",
        "key:",
    ] {
        assert!(
            ran.stdout
                .lines()
                .any(|l| l.contains("ok") && l.contains(name)),
            "no ok line naming {name} in:\n{}",
            ran.stdout
        );
    }
    assert!(ran.stdout.contains("loopback"));
    assert!(ran.stdout.contains("1 logs in"));
    assert!(ran.stdout.contains("mode 0600"));
    assert!(ran.stdout.contains("doctor: all checks passed."));
    assert!(!ran.stdout.contains(SECRET), "the key value never prints");
    assert!(!ran.stderr.contains(SECRET));
}

#[test]
fn a_key_that_is_present_in_the_environment_is_reported_without_its_value() {
    let (logs, _) = world("doctor-env");
    let out = Command::new(env!("CARGO_BIN_EXE_cinnabar"))
        .args([
            "doctor",
            "--palette",
            PALETTE,
            "--assets",
            ASSETS,
            "--logs",
            s(&logs),
        ])
        .env("OPENCODE_GO_API_KEY", SECRET)
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    assert!(stdout.contains("present in the environment"));
    assert!(!stdout.contains(SECRET));
}

#[test]
fn a_group_readable_key_file_fails_the_check_and_never_prints_the_value() {
    let (logs, env) = world("doctor-mode");
    fs::set_permissions(&env, fs::Permissions::from_mode(0o644)).unwrap();
    let ran = doctor(&[
        "--palette",
        PALETTE,
        "--assets",
        ASSETS,
        "--logs",
        s(&logs),
        "--env-file",
        s(&env),
    ]);
    assert_eq!(ran.code, 1, "{}", ran.stdout);
    assert!(ran.stdout.contains("fail"));
    assert!(ran.stdout.contains("0644"));
    assert!(ran.stdout.contains("0600"));
    assert!(ran.stdout.contains("something is wrong"));
    assert!(!ran.stdout.contains(SECRET));
}

#[test]
fn a_missing_palette_and_a_missing_logs_folder_each_fail_by_name() {
    let (logs, env) = world("doctor-missing");
    let ran = doctor(&[
        "--palette",
        "palettes/not-a-palette.json",
        "--assets",
        ASSETS,
        "--logs",
        s(&logs.join("nope")),
        "--env-file",
        s(&env),
    ]);
    assert_eq!(ran.code, 1);
    assert!(
        ran.stdout
            .lines()
            .any(|l| l.contains("fail") && l.contains("palette:"))
    );
    assert!(
        ran.stdout
            .lines()
            .any(|l| l.contains("fail") && l.contains("logs:"))
    );
}

#[test]
fn a_non_loopback_bind_fails_the_listener_check() {
    let (logs, env) = world("doctor-bind");
    let ran = doctor(&[
        "--palette",
        PALETTE,
        "--assets",
        ASSETS,
        "--logs",
        s(&logs),
        "--env-file",
        s(&env),
        "--bind",
        "0.0.0.0:8898",
    ]);
    assert_eq!(ran.code, 1, "{}", ran.stdout);
    assert!(ran.stdout.contains("not loopback"));
}

#[test]
fn probe_answers_past_a_running_viewer_and_fails_when_nothing_is_there() {
    let (logs, _) = world("doctor-probe");
    let serving = serve(ASSETS, &logs);
    let ran = doctor(&["--probe", "--bind", &serving.addr]);
    assert_eq!(ran.code, 0, "{}\n{}", ran.stdout, ran.stderr);
    assert!(
        ran.stdout
            .lines()
            .any(|l| l.contains("ok") && l.contains("probe:")),
        "{}",
        ran.stdout
    );
    assert!(ran.stdout.contains("\"status\":\"ok\""), "{}", ran.stdout);
    assert!(ran.stdout.contains(cinnabar::version::VERSION));
    drop(serving);

    let ran = doctor(&["--probe", "--bind", "127.0.0.1:1"]);
    assert_eq!(ran.code, 1, "{}", ran.stdout);
    assert!(
        ran.stdout
            .lines()
            .any(|l| l.contains("fail") && l.contains("probe:"))
    );
}
