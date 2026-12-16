//! The manifest: provenance for a published asset, written by `publish` and never by hand.
//!
//! It is what C9 checks, what makes C5 possible later, and how anyone finds out why an asset
//! with a failing check should not be used (`assets/README.md`).

use serde::{Deserialize, Serialize};

use crate::gate::CheckResult;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    /// The format: `micro`, `prop`, `actor`, `structure`, `room` or `map`.
    pub kind: String,
    pub w: u32,
    pub h: u32,
    pub palette: String,
    pub palette_version: u32,
    /// Hash of the palette file, so an asset painted against a proposal can be told apart from
    /// one painted against the final sheet (K31).
    pub palette_hash: String,
    /// What the asset sits on, as ramp or colour names. C5 measures against this.
    pub ground: Vec<String>,
    /// The largest whole-number magnification at which the asset still fits one screen.
    pub scale: u32,
    pub sitting: String,
    pub persona: String,
    /// SHA-256 of the persona file's text. Optional in the type so manifests written before
    /// personas were read from their files still deserialize (K47).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub persona_hash: String,
    /// The brief's name, and a hash of its text (K20).
    pub brief: String,
    pub brief_hash: String,
    /// Who or what painted it. `scripted` for a script, a model id once there is a model.
    pub model: String,
    /// `YYYY-MM-DD`, UTC.
    pub date: String,
    /// What the gate measured at the moment of publishing.
    pub checks: Vec<CheckResult>,
}

impl Manifest {
    /// The provenance fields C9 insists on, by name, that are empty. A manifest that cannot say
    /// who made it, when, from what brief and in which sitting is not provenance.
    pub fn missing_provenance(&self) -> Vec<&'static str> {
        [
            ("model", &self.model),
            ("date", &self.date),
            ("persona", &self.persona),
            ("brief", &self.brief),
            ("sitting", &self.sitting),
        ]
        .into_iter()
        .filter(|(_, value)| value.trim().is_empty())
        .map(|(name, _)| name)
        .collect()
    }
}

#[cfg(test)]
impl Manifest {
    /// A complete, valid manifest, for tests in other modules.
    pub(crate) fn sample() -> Manifest {
        Manifest {
            id: "crate-01".into(),
            kind: "prop".into(),
            w: 16,
            h: 16,
            palette: "dusk-salvage".into(),
            palette_version: 2,
            palette_hash: "abc".into(),
            ground: vec!["ground".into()],
            scale: 11,
            sitting: "s-1".into(),
            persona: "sprite-painter".into(),
            persona_hash: "personahash".into(),
            brief: "valley-01".into(),
            brief_hash: "def".into(),
            model: "scripted".into(),
            date: "2026-12-08".into(),
            checks: vec![],
        }
    }
}

/// How many fields C9 requires.
pub const PROVENANCE_FIELDS: usize = 5;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_complete_manifest_has_nothing_missing() {
        assert!(Manifest::sample().missing_provenance().is_empty());
    }

    #[test]
    fn each_empty_provenance_field_is_named() {
        let mut m = Manifest::sample();
        m.model = String::new();
        m.brief = "  ".into();
        assert_eq!(m.missing_provenance(), ["model", "brief"]);
    }

    #[test]
    fn it_round_trips_through_json() {
        let m = Manifest::sample();
        let back: Manifest = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(back, m);
    }
}
