//! The asset library: `assets/<id>/<id>.png` and `manifest.json`, one folder each.
//!
//! The PNG is **indexed**: its palette is our palette in our order and its pixels are our
//! palette indices, so the file is the canvas with a header and reading it back is lossless.
//! Index 255 is `EMPTY`, and it is the one transparent entry. That is also why the file is
//! small, and why it can be read back to check a sprite against another (C4) or to place it on
//! a map later.

use std::fs;
use std::io::{BufReader, Cursor};
use std::path::Path;

use crate::canvas::{Canvas, EMPTY};
use crate::error::{Error, Result};
use crate::manifest::Manifest;
use crate::palette::Palette;

/// Why a publish did not happen.
#[derive(Debug)]
pub enum PublishError {
    /// An asset with this id is already in the library. Published assets are not overwritten:
    /// a better version gets a new id, so the earlier one stays as evidence.
    Exists,
    Failed(Error),
}

impl From<Error> for PublishError {
    fn from(error: Error) -> Self {
        PublishError::Failed(error)
    }
}

/// An asset or sitting id: a short, boring alphabet. It becomes a folder name, so this is also
/// what stops `../../x` from naming one.
pub fn valid_id(id: &str) -> bool {
    let boring = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.';
    !id.is_empty() && id.len() <= 64 && !id.starts_with('.') && id.chars().all(boring)
}

/// Write an asset into `library/<id>/`. Fails with `Exists` rather than overwrite one, and if
/// anything goes wrong half way the half-written folder is removed.
pub fn publish(
    library: &Path,
    manifest: &Manifest,
    canvas: &Canvas,
    palette: &Palette,
) -> std::result::Result<(), PublishError> {
    if !valid_id(&manifest.id) {
        return Err(Error::Script(format!("asset id `{}` is not allowed", manifest.id)).into());
    }
    fs::create_dir_all(library)
        .map_err(|e| Error::io(format!("cannot create {}", library.display()), e))?;
    let folder = library.join(&manifest.id);
    // `create_dir` fails if the folder exists, which makes "is it taken?" and "claim it" one
    // atomic step instead of a check followed by a race.
    match fs::create_dir(&folder) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(PublishError::Exists);
        }
        Err(e) => {
            return Err(Error::io(format!("cannot create {}", folder.display()), e).into());
        }
    }

    let written = write_files(&folder, manifest, canvas, palette);
    if let Err(error) = written {
        let _ = fs::remove_dir_all(&folder);
        return Err(error.into());
    }
    Ok(())
}

fn write_files(
    folder: &Path,
    manifest: &Manifest,
    canvas: &Canvas,
    palette: &Palette,
) -> Result<()> {
    let png_path = folder.join(format!("{}.png", manifest.id));
    fs::write(&png_path, encode_indexed(canvas, palette)?)
        .map_err(|e| Error::io(format!("cannot write {}", png_path.display()), e))?;

    let mut json = serde_json::to_string_pretty(manifest)
        .map_err(|e| Error::json("cannot encode the manifest", e))?;
    json.push('\n');
    let manifest_path = folder.join("manifest.json");
    fs::write(&manifest_path, json)
        .map_err(|e| Error::io(format!("cannot write {}", manifest_path.display()), e))
}

/// The canvas as an indexed PNG in our palette's order.
pub fn encode_indexed(canvas: &Canvas, palette: &Palette) -> Result<Vec<u8>> {
    let png_error = |e: png::EncodingError| Error::Canvas(format!("cannot encode a PNG: {e}"));

    // A PNG palette has 256 entries. Ours fills the front, and the last is the transparent one.
    let mut plte = vec![0u8; 256 * 3];
    for index in 0..palette.len() {
        if let Some(colour) = palette.colour(index as u8) {
            plte[index * 3..index * 3 + 3].copy_from_slice(&colour.rgb);
        }
    }
    // Opaque everywhere except the entry for `EMPTY`.
    let mut trns = vec![255u8; 256];
    trns[usize::from(EMPTY)] = 0;

    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, canvas.width(), canvas.height());
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(plte);
    encoder.set_trns(trns);
    let mut writer = encoder.write_header().map_err(png_error)?;
    writer
        .write_image_data(canvas.pixels())
        .map_err(png_error)?;
    writer.finish().map_err(png_error)?;
    Ok(bytes)
}

/// Read an indexed PNG written by `publish` back into a canvas, indices and all.
pub fn read_canvas(path: &Path) -> Result<Canvas> {
    let file = fs::File::open(path)
        .map_err(|e| Error::io(format!("cannot open {}", path.display()), e))?;
    decode_indexed(BufReader::new(file), &path.display().to_string())
}

pub fn decode_indexed<R: std::io::BufRead + std::io::Seek>(
    source: R,
    what: &str,
) -> Result<Canvas> {
    let bad = |message: String| Error::Canvas(format!("{what}: {message}"));
    // The decoder's default leaves indexed data as indices, which is exactly what is wanted.
    let mut reader = png::Decoder::new(source)
        .read_info()
        .map_err(|e| bad(format!("not a readable PNG: {e}")))?;
    let (color, depth) = reader.output_color_type();
    if color != png::ColorType::Indexed || depth != png::BitDepth::Eight {
        return Err(bad(format!(
            "expected an 8-bit indexed PNG, found {color:?} at {depth:?}"
        )));
    }
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| bad("its size does not fit in memory".to_string()))?;
    let mut buffer = vec![0; size];
    let info = reader
        .next_frame(&mut buffer)
        .map_err(|e| bad(format!("cannot decode it: {e}")))?;
    buffer.truncate(info.buffer_size());
    Canvas::from_pixels(info.width, info.height, buffer)
}

/// Every published asset's manifest, by id. A library that does not exist yet is empty, and a
/// folder with no manifest is skipped: it is not an asset, whatever else is in it.
pub fn list(library: &Path) -> Result<Vec<Manifest>> {
    let entries = match fs::read_dir(library) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(Error::io(format!("cannot read {}", library.display()), e));
        }
    };
    let mut manifests = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|e| Error::io(format!("cannot read {}", library.display()), e))?;
        let path = entry.path().join("manifest.json");
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let manifest: Manifest = serde_json::from_str(&text)
            .map_err(|e| Error::json(format!("{} is not a manifest", path.display()), e))?;
        manifests.push(manifest);
    }
    manifests.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(manifests)
}

/// One asset's manifest, by id.
pub fn manifest(library: &Path, id: &str) -> Result<Manifest> {
    if !valid_id(id) {
        return Err(Error::Script(format!("asset id `{id}` is not allowed")));
    }
    let path = library.join(id).join("manifest.json");
    let text = fs::read_to_string(&path)
        .map_err(|e| Error::io(format!("cannot read {}", path.display()), e))?;
    serde_json::from_str(&text)
        .map_err(|e| Error::json(format!("{} is not a manifest", path.display()), e))
}

/// An asset's canvas, by id.
pub fn load(library: &Path, id: &str) -> Result<Canvas> {
    if !valid_id(id) {
        return Err(Error::Script(format!("asset id `{id}` is not allowed")));
    }
    read_canvas(&library.join(id).join(format!("{id}.png")))
}

/// Decode from memory, for tests.
pub fn decode_bytes(bytes: Vec<u8>) -> Result<Canvas> {
    decode_indexed(Cursor::new(bytes), "bytes")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Palette {
        Palette::from_json(
            r##"{"name":"t","version":1,"colours":[
                {"name":"a","hex":"#102030"},{"name":"b","hex":"#FF0000"}]}"##,
        )
        .unwrap()
    }

    fn manifest(id: &str) -> Manifest {
        Manifest {
            id: id.into(),
            kind: "prop".into(),
            w: 2,
            h: 2,
            palette: "t".into(),
            palette_version: 1,
            palette_hash: "h".into(),
            ground: vec![],
            scale: 90,
            sitting: "s".into(),
            persona: "p".into(),
            persona_hash: "ph".into(),
            brief: "b".into(),
            brief_hash: "bh".into(),
            model: "scripted".into(),
            author: None,
            date: "2026-12-08".into(),
            checks: vec![],
        }
    }

    fn library(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cinnabar-assets-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn canvas() -> Canvas {
        Canvas::from_pixels(2, 2, vec![0, EMPTY, EMPTY, 1]).unwrap()
    }

    #[test]
    fn an_indexed_png_reads_back_to_the_same_indices_including_empty() {
        let bytes = encode_indexed(&canvas(), &palette()).unwrap();
        let back = decode_bytes(bytes).unwrap();
        assert_eq!(back, canvas());
        assert_eq!(back.hash(), canvas().hash());
    }

    #[test]
    fn the_png_carries_the_palette_and_makes_only_empty_transparent() {
        let bytes = encode_indexed(&canvas(), &palette()).unwrap();
        let reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
        let info = reader.info();
        let plte = info.palette.as_ref().unwrap();
        assert_eq!(&plte[..6], &[0x10, 0x20, 0x30, 0xFF, 0, 0]);
        let trns = info.trns.as_ref().unwrap();
        assert_eq!(trns.len(), 256);
        assert_eq!(trns[255], 0);
        assert!(trns[..255].iter().all(|&a| a == 255));
    }

    #[test]
    fn publishing_writes_the_png_and_the_manifest_and_lists_it() {
        let lib = library("publish");
        publish(&lib, &manifest("crate-01"), &canvas(), &palette()).unwrap();
        assert!(lib.join("crate-01/crate-01.png").is_file());
        assert!(lib.join("crate-01/manifest.json").is_file());

        let listed = list(&lib).unwrap();
        assert_eq!(listed, vec![manifest("crate-01")]);
        assert_eq!(load(&lib, "crate-01").unwrap(), canvas());
        let _ = fs::remove_dir_all(&lib);
    }

    #[test]
    fn a_published_asset_is_never_overwritten() {
        let lib = library("exists");
        publish(&lib, &manifest("crate-01"), &canvas(), &palette()).unwrap();
        let before = fs::read(lib.join("crate-01/crate-01.png")).unwrap();
        let other = Canvas::from_pixels(2, 2, vec![1, 1, 1, 1]).unwrap();
        let again = publish(&lib, &manifest("crate-01"), &other, &palette());
        assert!(matches!(again, Err(PublishError::Exists)));
        assert_eq!(fs::read(lib.join("crate-01/crate-01.png")).unwrap(), before);
        let _ = fs::remove_dir_all(&lib);
    }

    #[test]
    fn an_id_that_could_name_a_path_is_refused() {
        let lib = library("ids");
        for id in ["../x", "a/b", ".hidden", "", "has space"] {
            let result = publish(&lib, &manifest(id), &canvas(), &palette());
            assert!(matches!(result, Err(PublishError::Failed(_))), "`{id}`");
        }
        assert!(!lib.parent().unwrap().join("x").exists());
        let _ = fs::remove_dir_all(&lib);
    }

    #[test]
    fn a_missing_library_is_empty_and_a_folder_with_no_manifest_is_skipped() {
        let lib = library("empty");
        assert!(list(&lib).unwrap().is_empty());
        fs::create_dir_all(lib.join("stray")).unwrap();
        fs::write(lib.join("stray/notes.txt"), "not an asset").unwrap();
        publish(&lib, &manifest("b-01"), &canvas(), &palette()).unwrap();
        publish(&lib, &manifest("a-01"), &canvas(), &palette()).unwrap();
        let ids: Vec<String> = list(&lib).unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["a-01", "b-01"], "sorted by id, stray folder ignored");
        let _ = fs::remove_dir_all(&lib);
    }

    #[test]
    fn a_png_that_is_not_indexed_is_refused_by_the_reader() {
        let rgb = crate::render::encode_png(&crate::render::Image {
            width: 1,
            height: 1,
            rgb: vec![1, 2, 3],
        })
        .unwrap();
        assert!(decode_bytes(rgb).is_err());
        assert!(decode_bytes(b"not a png".to_vec()).is_err());
    }
}
