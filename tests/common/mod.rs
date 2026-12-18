//! Helpers shared by the acceptance tests: run the built binary, build scripts, read logs.
//!
//! Each test file is compiled as its own crate and uses a different part of this, so the unused
//! parts of each are expected.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use cinnabar::log::{Body, read_events};

pub const PALETTE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/palettes/dusk-salvage.json");
pub const PERSONAS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/personas");

pub struct Ran {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Ran {
    /// The value of a `key: value` line the binary printed.
    pub fn field(&self, key: &str) -> String {
        let prefix = format!("{key}: ");
        self.stdout
            .lines()
            .find_map(|l| l.strip_prefix(&prefix))
            .unwrap_or_else(|| panic!("no `{key}` line in:\n{}", self.stdout))
            .to_string()
    }
}

pub fn cinnabar(args: &[&str]) -> Ran {
    let out = Command::new(env!("CARGO_BIN_EXE_cinnabar"))
        .args(args)
        .output()
        .expect("the cinnabar binary should run");
    Ran {
        code: out.status.code().expect("exited normally"),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cinnabar-it-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Run a script file and return what it did. `fixed` stamps every event with time 0.
pub fn run_script(dir: &Path, name: &str, script: &str, fixed: bool) -> (Ran, PathBuf, PathBuf) {
    let script_path = dir.join(format!("{name}.script.json"));
    let log = dir.join(format!("{name}.jsonl"));
    let canvas = dir.join(format!("{name}.canvas.json"));
    let out = dir.join("out");
    let assets = dir.join("assets");
    fs::write(&script_path, script).unwrap();
    let mut args = vec![
        "run",
        "--script",
        s(&script_path),
        "--palette",
        PALETTE,
        "--personas",
        PERSONAS,
        "--log",
        s(&log),
        "--canvas-out",
        s(&canvas),
        "--out",
        s(&out),
        "--assets",
        s(&assets),
    ];
    if fixed {
        args.extend(["--fixed-clock", "0"]);
    }
    (cinnabar(&args), log, canvas)
}

pub fn replay(log: &Path, canvas_out: &Path) -> Ran {
    cinnabar(&[
        "replay",
        "--log",
        s(log),
        "--palette",
        PALETTE,
        "--canvas-out",
        s(canvas_out),
    ])
}

/// A 16x16 sitting from a list of steps, each given as raw JSON.
pub fn script(config: &str, steps: &[&str]) -> String {
    format!(
        r#"{{"sitting":"s-test","persona":"sprite-painter","brief":"test","canvas":{{"width":16,"height":16}},
            "config":{config},"steps":[{}]}}"#,
        steps.join(",")
    )
}

pub fn px(x: u32, y: u32, c: &str) -> String {
    format!(r#"{{"tool":"px","args":{{"x":{x},"y":{y},"c":"{c}"}}}}"#)
}

pub fn step(calls: &[&str]) -> String {
    format!(r#"{{"calls":[{}]}}"#, calls.join(","))
}

pub const UNDO: &str = r#"{"tool":"undo"}"#;
pub const DONE: &str = r#"{"tool":"done"}"#;

pub fn events_of(log: &Path) -> Vec<Body> {
    read_events(&fs::read_to_string(log).unwrap())
        .unwrap()
        .into_iter()
        .map(|e| e.body)
        .collect()
}

pub fn fixture(name: &str) -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .unwrap()
}

/// Decode a PNG written by the binary into `(width, height, rgb bytes)`.
pub fn decode_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .expect("a PNG the binary wrote should decode");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a known size")];
    let info = reader.next_frame(&mut buffer).unwrap();
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

/// The RGB of a palette colour, read from the vendored palette file.
pub fn rgb_of(colour: &str) -> [u8; 3] {
    let palette = cinnabar::palette::Palette::load(std::path::Path::new(PALETTE)).unwrap();
    let index = palette.index_of(colour).expect("a colour in the palette");
    palette.colour(index).unwrap().rgb
}

pub fn pixel_at(rgb: &[u8], width: u32, x: u32, y: u32) -> [u8; 3] {
    let at = ((y * width + x) * 3) as usize;
    [rgb[at], rgb[at + 1], rgb[at + 2]]
}
