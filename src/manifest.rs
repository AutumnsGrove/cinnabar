//! The manifest: provenance for a published asset, written by `publish` and never by hand.
//!
//! It is what C9 checks, what makes C5 possible later, and how anyone finds out why an asset
//! with a failing check should not be used (`assets/README.md`).

use serde::{Deserialize, Serialize};

use crate::gate::CheckResult;

/// Who authored a drawing when a coding agent painted the pixel-grid SVG and Cinnabar's scripted
/// sitting applied it (K50, K51). Absent for a scripted sitting with no author recorded and for
/// a sitting a model drove step by step — there the `model` field is the whole story.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Author {
    /// The harness that painted: `claude-code`.
    pub tool: String,
    /// The model id the harness resolved to, e.g. `claude-haiku-5-5`. The manifest's `model`
    /// repeats this so a reader who does not know about `author` still sees who made it.
    pub model: String,
    /// The harness session id, so the conversation can be resumed or read later.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub session_id: String,
    /// Revision passes run after the first drawing (0 means the first drawing shipped).
    #[serde(default)]
    pub revisions: u32,
    /// US dollars at list price as the harness reported them. On her Claude Code subscription
    /// this is a list-price estimate, not a bill, and it is cumulative per session, not summed
    /// across passes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// What `cost_usd` is: `list` for a list-price estimate on a subscription.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cost_basis: String,
}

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
    /// Who authored the drawing, when a coding agent painted it (K51). Optional so manifests
    /// written before the author route still deserialize.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<Author>,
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
            author: None,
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

    #[test]
    fn an_author_block_round_trips_and_is_absent_when_none() {
        let mut m = Manifest::sample();
        m.author = Some(Author {
            tool: "claude-code".into(),
            model: "claude-haiku-5-5".into(),
            session_id: "e231d750".into(),
            revisions: 2,
            cost_usd: Some(0.0325),
            cost_basis: "list".into(),
        });
        let text = serde_json::to_string(&m).unwrap();
        assert!(text.contains("\"author\""));
        let back: Manifest = serde_json::from_str(&text).unwrap();
        assert_eq!(back, m);

        let plain = Manifest::sample();
        assert!(!serde_json::to_string(&plain).unwrap().contains("author"));
    }

    #[test]
    fn a_manifest_from_before_the_author_route_still_reads() {
        let text = serde_json::to_string(&Manifest::sample()).unwrap();
        let back: Manifest = serde_json::from_str(&text).unwrap();
        assert_eq!(back.author, None);
    }
}
