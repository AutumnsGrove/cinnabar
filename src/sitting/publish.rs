//! `publish`, and the asset library reads: the part of the sitting that touches `assets/`.
//!
//! A child of `sitting` so it can use the loop's private state, and its own file so the loop
//! stays about the loop. `publish` is how a sitting finishes an asset: it writes the folder and
//! the manifest, and from then on the canvas is fixed.

use std::io::Write;

use serde::Deserialize;
use serde_json::Value;

use super::{Sitting, ToolReturn, parse_args};
use crate::assets::{self, PublishError};
use crate::error::Result;
use crate::formats;
use crate::gate::{self, CheckResult};
use crate::log::Body;
use crate::manifest::Manifest;
use crate::tools::Refusal;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishArgs {
    name: String,
    ground: Option<Vec<String>>,
}

impl<W: Write> Sitting<'_, W> {
    /// `publish`: name the asset, declare what it sits on, and write it to the library.
    ///
    /// An asset that fails a check may still be published. Abandoned work is evidence, and
    /// rule 6 says a gate that passes is not proof; what the manifest does is record the
    /// failures, so anyone who comes to use the asset finds out why they should not.
    pub(super) fn publish(&mut self, args: &Value) -> Result<ToolReturn> {
        let a = match parse_args::<PublishArgs>("publish", args) {
            Ok(a) => a,
            Err(refusal) => return self.refuse("publish", &refusal),
        };
        let Some(kind) = self.definition.kind.clone() else {
            let r = Refusal::Unsupported(
                "this sitting is not making an asset: its definition declares no kind".into(),
            );
            return self.refuse("publish", &r);
        };
        if let Some(done) = &self.published {
            let r = Refusal::Unsupported(format!(
                "this sitting already published `{}`; one sitting makes one asset",
                done.id
            ));
            return self.refuse("publish", &r);
        }
        let Some(library) = self.options.assets_dir.clone() else {
            let r = Refusal::Unsupported("no asset library is configured".into());
            return self.refuse("publish", &r);
        };
        if !assets::valid_id(&a.name) {
            let r = Refusal::BadArgs(format!(
                "asset name `{}` must be 1 to 64 characters of letters, digits, - _ and ., not starting with a dot",
                a.name
            ));
            return self.refuse("publish", &r);
        }

        let ground = a.ground.unwrap_or_else(|| self.definition.ground.clone());
        if ground.is_empty() {
            let r = Refusal::BadArgs(
                "declare the ground this sits on: `ground` names ramps or colours, and C5 measures against it"
                    .into(),
            );
            return self.refuse("publish", &r);
        }
        if let Some(unknown) = ground
            .iter()
            .find(|g| self.palette.ramp(g).is_none() && self.palette.index_of(g).is_none())
        {
            let r = Refusal::BadArgs(format!(
                "ground `{unknown}` is neither a ramp nor a colour in the {} palette",
                self.palette.name
            ));
            return self.refuse("publish", &r);
        }

        // What the gate says right now, against the ground just declared. C9 is left out of the
        // record: it asks whether this very manifest exists and is complete, so it cannot be
        // written into the manifest it is about.
        let checks: Vec<CheckResult> = gate::run(&self.canvas, &self.context(&ground, None))
            .into_iter()
            .filter(|r| r.id != "C9")
            .collect();

        let manifest = Manifest {
            id: a.name.clone(),
            kind: kind.clone(),
            w: self.canvas.width(),
            h: self.canvas.height(),
            palette: self.palette.name.clone(),
            palette_version: self.palette.version,
            palette_hash: self.palette.hash.clone(),
            ground,
            scale: formats::scale_factor(self.canvas.width(), self.canvas.height()),
            sitting: self.definition.sitting.clone(),
            persona: self.persona.name.clone(),
            persona_hash: self.persona.hash.clone(),
            brief: self.definition.brief_id.clone(),
            brief_hash: self.brief_hash.clone(),
            model: self.model.clone(),
            author: self.author.clone(),
            date: crate::date::iso_date(self.log.now()),
            checks,
        };

        match assets::publish(&library, &manifest, &self.canvas, self.palette) {
            Ok(()) => {}
            Err(PublishError::Exists) => {
                let r = Refusal::Exists(format!(
                    "an asset called `{}` is already in the library; a better one needs a new name",
                    a.name
                ));
                return self.refuse("publish", &r);
            }
            Err(PublishError::Failed(error)) => return Err(error),
        }

        let failures = gate::failures(&manifest.checks);
        let verdict = if failures.is_empty() {
            "all checks that apply passed".to_string()
        } else {
            format!("failing {}", failures.join(", "))
        };
        let text = format!(
            "published `{}` as {} {}x{} in {}; {verdict}",
            manifest.id, manifest.kind, manifest.w, manifest.h, manifest.palette
        );
        self.log.append(Body::Publish {
            asset: a.name,
            kind,
            canvas_hash: self.canvas.hash(),
            failures,
        })?;
        self.published = Some(manifest);
        Ok(ToolReturn::text(text))
    }

    /// The canvas of a published asset, for `stamp`. Refused if there is no library, no such
    /// asset, or the asset was painted in a different palette, since its pixel values are
    /// indices into that palette and would mean other colours here.
    pub(super) fn stamp_source(
        &self,
        id: &str,
    ) -> std::result::Result<crate::canvas::Canvas, Refusal> {
        let Some(library) = &self.options.assets_dir else {
            return Err(Refusal::Unsupported(
                "no asset library is configured".into(),
            ));
        };
        if !assets::valid_id(id) {
            return Err(Refusal::BadArgs(format!("asset id `{id}` is not allowed")));
        }
        let unknown = |e: crate::error::Error| {
            Refusal::UnknownAsset(format!("`{id}` could not be read from the library: {e}"))
        };
        let manifest = assets::manifest(library, id).map_err(unknown)?;
        if manifest.palette != self.palette.name {
            return Err(Refusal::Unsupported(format!(
                "`{id}` was painted in the {} palette, not {}, so its pixels would mean other colours",
                manifest.palette, self.palette.name
            )));
        }
        assets::load(library, id).map_err(unknown)
    }

    /// `read assets`: what is in the library, one line each. The outer `Result` is a failure of
    /// the harness; the inner one is a refusal for the painter.
    pub(super) fn assets_text(&self) -> Result<std::result::Result<String, Refusal>> {
        let Some(library) = &self.options.assets_dir else {
            return Ok(Err(Refusal::Unsupported(
                "no asset library is configured".into(),
            )));
        };
        let manifests = assets::list(library)?;
        if manifests.is_empty() {
            return Ok(Ok("(no assets published)".to_string()));
        }
        let lines: Vec<String> = manifests
            .iter()
            .map(|m| {
                let failing = gate::failures(&m.checks);
                let verdict = if failing.is_empty() {
                    "passed".to_string()
                } else {
                    format!("failing {}", failing.join(", "))
                };
                format!("{}: {} {}x{}, {verdict}", m.id, m.kind, m.w, m.h)
            })
            .collect();
        Ok(Ok(lines.join("\n")))
    }
}
