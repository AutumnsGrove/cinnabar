//! Personas: the artist prefix for a sitting, read from `personas/<name>.md`.
//!
//! A persona is a prompt, so it is versioned as a file and hashed like the palette (K31, K41):
//! the hash goes in the log and in the manifest, and it is the hash of the **text**, not the
//! name. Two sittings with the same persona name and different instructions are therefore
//! distinguishable after the fact.

use std::path::Path;

use crate::assets;
use crate::error::{Error, Result};
use crate::hash::sha256_hex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Persona {
    /// The name the sitting asked for, also the file stem.
    pub name: String,
    /// The file's text, verbatim: it is the system prompt.
    pub text: String,
    /// SHA-256 of `text`.
    pub hash: String,
}

/// Read `personas/<name>.md`. The name is held to the same boring alphabet as an asset id
/// because it is half of a path, and an empty or missing persona is an error rather than an
/// empty prompt: a sitting with no instructions is a sitting nobody can explain afterwards.
pub fn load(dir: &Path, name: &str) -> Result<Persona> {
    if !assets::valid_id(name) {
        return Err(Error::Script(format!(
            "persona `{name}` must be 1 to 64 characters of letters, digits, - _ and ., not starting with a dot"
        )));
    }
    let path = dir.join(format!("{name}.md"));
    let text = std::fs::read_to_string(&path).map_err(|e| {
        Error::io(
            format!(
                "cannot read persona `{name}` from {} (expected a markdown file named for the persona)",
                path.display()
            ),
            e,
        )
    })?;
    if text.trim().is_empty() {
        return Err(Error::Script(format!(
            "persona `{name}` at {} is empty",
            path.display()
        )));
    }
    let hash = sha256_hex(&[text.as_bytes()]);
    Ok(Persona {
        name: name.to_string(),
        text,
        hash,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_personas() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("personas")
    }

    #[test]
    fn a_persona_is_read_verbatim_and_hashed_by_its_text() {
        let p = load(&repo_personas(), "sprite-painter").unwrap();
        let on_disk = std::fs::read_to_string(repo_personas().join("sprite-painter.md")).unwrap();
        assert_eq!(p.name, "sprite-painter");
        assert_eq!(p.text, on_disk);
        assert_eq!(p.hash, sha256_hex(&[on_disk.as_bytes()]));
        assert_eq!(p.hash.len(), 64);
    }

    #[test]
    fn a_persona_name_cannot_walk_out_of_the_folder() {
        for name in ["../sprite-painter", "a/b", ".hidden", "", "has space"] {
            let err = load(&repo_personas(), name).unwrap_err().to_string();
            assert!(err.contains("persona"), "{name}: {err}");
        }
    }

    #[test]
    fn a_missing_persona_says_which_file_it_looked_for() {
        let err = load(&repo_personas(), "nobody").unwrap_err().to_string();
        assert!(err.contains("nobody.md"), "{err}");
    }
}
