# Plan

The order to build this in. Each milestone is finished when its **acceptance** is demonstrated, not when the code
exists. Milestone 0 has no model in it and must not be skipped — everything after it is built on whether it is right.

Rig's warning applies with force here: **do not claim something works because it compiles or because it runs.** Drive
it, attach the log, look at the picture.

---

## Intake

Filled 2026-12-07, from the homelab's `docs/project-start.md` §4, **before any code**. That sheet's rule is the reason
this section exists: an unanswered line is a decision made badly at 11pm on deploy day, so every line below is either
answered or deferred with the milestone that answers it and the question number in [`DECISIONS.md`](DECISIONS.md).

- **Name:** Cinnabar (K24).
- **One sentence.** A studio where a cheap model makes game assets for Rig over a long sitting, with tools, a named
  palette, an append-only log and an arithmetic gate, running unattended on the homelab.
- **Homelab doc:** `homelab/docs/cinnabar.md`, written 2026-12-07 with planned status. Meridian issue
  [#45](https://github.com/AutumnsGrove/Meridian/issues/45).
- **Port:** **8898**. Verified free on the potato 2026-12-07, recorded in the homelab README port map the same day. Lowest
  free in the 8891–8999 block.
- **Backend:** **Rust**, per K6. This is the homelab's first Rust service, so the project sheet's §8 is proved here
  rather than copied: [`STACK.md`](../STACK.md) is the crate list, and milestone 0's build log corrects the sheet where
  it turns out to be wrong.
- **Frontend:** SvelteKit at milestone 3, the steering surface, `adapter-static`, embedded in the binary. Milestones 0–2
  are a CLI: **no web page, no Node at runtime**.
- **Data, and which part is irreplaceable:**
  - sitting logs (JSONL) and journals (SQLite) — `~/Cinnabar/data/`, **irreplaceable, the artefact**, backed up.
  - published assets and their manifests — `assets/` in this repo, committed, small.
  - regenerable: `out/` previews, `sittings/` scratch, and anything under `/models/` or `/big/`. None of it is a backup's
    business, and all of it is pruned or excluded.
- **Backup:** its own R2 bucket, **`cinnabar-backups`** (§8.5 of the sheet — a bucket per project, not a prefix in
  somebody else's), nightly: JSONL mirrored as files, SQLite through `VACUUM INTO`, 30 days kept, and a restore drilled
  into an empty directory before milestone 6 counts as finished. **The bucket does not exist yet and an agent does not
  create it** (O9).
- **Exposure:** loopback only, `tailscale serve` in front. No Funnel, no public DNS, no accounts. The tailnet is the
  boundary.
- **Identity lock:** `Host` allowlist plus `Origin` on every state-changing request — the Sepia shape. **Not** the
  `Tailscale-User-Login` lock: there is no password or private writing here to protect. Revisit if a spend button ever
  appears on the page (O7).
- **Outbound calls:** exactly one, and not before milestone 2 — the model provider (opencode go / DeepSeek v4.1 flash,
  K7). No metadata service, no telemetry, no third-party font, icon or script at runtime. It is a deliberate, documented
  exception in the homelab doc, the same way Sepia's is.
- **Secrets:** the model key, one name, in `~/Cinnabar/.env` mode `0600`. Never in the repo, an `.env.example` value, a log
  line, a fixture or a command line. **Autumn places it and proves the local path first**; an agent does not (O8).
- **Models and providers:** one model per sitting, chosen by her (K7). A single Claude run is the quality baseline before
  the cheap path is settled.
- **Irreversible actions in the UI:** `publish` (writes an asset and its manifest), starting a batch (it spends money and
  runs for hours), and discarding a fork. Each confirms once and each is logged. `undo` is not in this list — it is
  logged, bounded and replayable by K3 and K16.
- **Limits, the first table:** the formats in [`SPEC.md`](SPEC.md) — `micro` 8×8 up to a free-size `map`, with the
  project canvas at 320×180 (K26); `max_steps` per sitting, logged with the sitting; steering queue cap of 3 notes per
  step; one scratch canvas per sitting in `sittings/`, capped and pruned on a timer (see [`DEPLOY.md`](DEPLOY.md)).
  Money per sitting is bounded by `max_steps` and gets a real number at milestone 2.
- **Mockups:** none, deliberately. Milestone 3's surface is designed from her iPad sketch in `briefs/`. An agent does not
  draw her layout, and rule 9 applies to UI copy as much as to artists' opinions.
- **Meridian:** tile in `everyday`, build stamp as the vital, actions `restart`, `stop`, `start`, `update`; the watcher
  unit observed. Whether `stop` should mean "finish this step and exit" is Cinnabar's call and is written into issue #45.
- **Post-boot check:** `check_docker_health cinnabar` and `check_http "Cinnabar" "http://localhost:8898/healthz"`.
- **Cloudflare Worker:** no. Nothing is shared outward, and assets leave the box by hand, into Rig.
- **Licence:** MIT for code (`LICENSE`), CC BY 4.0 for the written spec (`LICENSE-CONTENT.md`). What the *assets* are
  licensed under is Rig's decision and is still open there.

---

## 0. The loop, with a painter that is a script

**Deliverable.** A Rust binary that takes a sitting definition and a **scripted painter** — a fake model that emits tool
calls from a file — and runs the loop: build a prompt string, step, mutate the canvas, append to the log, drain the
queue, run the gate, end.

No network. No tokens. No model. No web surface.

**Why first.** The loop, the log and the undo are the parts that are hard to fix later and impossible to test through a
model. A model makes every failure ambiguous: was that the prompt, the harness, or the art?

**Acceptance — all four, shown with output:**

1. **Determinism.** Run the same scripted sitting twice. Canvas hashes match.
2. **Replay.** Replay from the log alone. Canvas hash matches the live run.
3. **Undo.** A script containing an `undo` replays to a canvas identical to the state of the run immediately before the
   undone op. A second consecutive `undo` is refused, logged, and does not fire.
4. **The gate bites.** Feed it a deliberately broken asset — one off-palette pixel, one door in the paint with no
   walkable cell behind it — and confirm it fails with the right check id.

**Do not** add a model, a web page, or a database here. Files are enough.

**Status, 2026-12-08.** All four acceptance items are demonstrated by `tests/milestone0.rs`, which drives the built
binary. Sabotaging `restore` fails four undo tests, and making C6 always pass fails three acceptance tests, so the
tests can fail. Acceptance 4 uses the door model from K37: a declared door rectangle over a blocked mask fails C6, and
one off-palette pixel fails C1, each with its own check id. **Not covered:** the wall half of C6, which waits for the
map room. Milestone 0 is done for what it set out to prove.

---

## 1. The sprite room, for real

**Deliverable.** Every tool in [`ROOMS.md`](ROOMS.md) § Room one except `search`, implemented against a real canvas type.
`look` returns a real image at 1:1 and at game scale. `publish` writes a manifest. Checks C1–C5 and C9 implemented.

**Acceptance.**

- A hand-written script paints a recognisable **16×16 crate** and passes the gate. Start with a crate, not a cart — the
  simplest thing that can be right or wrong.
- The same for a **24×16 cart** with one wheel visible, which is a silhouette problem rather than a colour problem.
- `look`'s game-scale image is legible, and the thumbnails are small enough to judge (C3 and C4 depend on it).
- A published asset appears in `assets/` with a manifest whose provenance fields are all filled.

**Do not** wire a model yet. If a scripted painter cannot make a crate, a model will not either, and the tools are the
reason.

**Status, 2026-12-08.** Built, and driven through the binary: every tool in `ROOMS.md` § Room one except `search`;
`look`; C1, C2, C3, C5 and C9, plus C4 for actors with a counterpart; `publish` and the manifest; and the first two
assets, [`crate-01`](../assets/crate-01) (16×16) and [`cart-01`](../assets/cart-01) (24×16), each reproducible from its
script in `scripts/` and checked by a test that regenerates it. A published asset appears in `assets/` with every
provenance field filled. The palette is `final` because of the crate (K43).

**Her judgement, 2026-12-08**, after looking at the zoom and frame pictures of both: *"oh these both look super cute!
this is great."* Those are her words and the only claim made on her behalf. The assets' first drafts passed the gate
and did not read (a dark outline that matched the ground, then a wheel whose spokes looked like a face), which is why a
passing gate was never treated as the verdict.

**Still open:** the limits are proposals from two assets and she has not weighed in on them or on how C5 is measured
(O13, O14), and C4 has only been shown on synthetic bodies, since there is no actor yet.

---

## 2. A model, one sitting, one asset

**Deliverable.** One model provider. Deepseek v4.1 flash through the opencode go subscription is the intended default
(K7); a Claude run happens once, as a quality baseline, before the cheap path is settled on.

**Acceptance.**

- One sitting paints one asset from one brief, unassisted, and the gate decides whether it worked.
- The log is readable by a human afterwards: what it looked at, what it changed, what failed.
- Autumn's judgement on that asset is recorded in this repo — her words, not a summary.
- Cost per sitting is recorded, in money, in the log or beside it. `K7` is a budget decision and needs a real number.

**Do not** tune the persona before there is an asset to tune it against.

**Status, 2026-12-16 — model-free half built, provider not.** The painter now gets the real prompt: persona text (read from `personas/<name>.md` and hashed into the log and the manifest), brief, palette, gate rules and last results, the tool surface as JSON Schema, the last 5 steps and their returned observations, and the drained notes. Every tool returns its observation to the painter, not only to the log (`Turn.observations`). Tested with `ScriptedPainter` and a recording painter in `tests/milestone2.rs`; no key, network or money. **Provider built, not yet driven live (2026-12-16).** `cinnabar paint` calls OpenCode Go's OpenAI-compatible endpoint with `deepseek-v4.1-flash`, sends the prompt, previous `look` pictures and tool schemas, and logs per-step `usage` plus `sitting.end.cost`: API `cost` (0 inside Go), `opencode.list_cost`, `opencode.allowance`, our rate-card `estimated_usd`, and token counts. No Claude baseline run (her call: the Claude Code skills already proved the harness route). Tested offline against a local HTTP listener and canned replies. **Seth and the painting, 2026-12-16.** `seth-03` (32×40 actor) published in 29 steps, all checks pass (C4 0.6 against amanda-03), $0.098247 list / $0.058948 Go allowance. `painting-01` (24×16 framed-landscape prop) published in 29 steps, all checks pass, $0.122243 list / $0.073346 allowance. Her judgement of `painting-01`, 2026-12-16, after the 29-step, ~30-minute sitting: *"it spent 30 minutes ON THAT!!!!! WHAT DA HELL LOL. that is a very just ok very basic painting. i am not feeling many things from looking at that. this is hilarious"* Her words, not a paraphrase; it is the clearest argument for K50. `seth-03` has not had a separate verdict yet. The first Amanda attempt (`s-amanda-04`, 35 steps) and the first painting attempt (`s-painting-01`, killed mid-sitting) did not publish; the time cost was the real finding: 20–30+ minutes each. **Her direction, 2026-12-16:** DeepSeek is an option, not the main route; Claude Code headless on the MacBook (Sonnet/Haiku) is the default authoring path, and the potato is the viewer/runner, never a coding agent. See K50.
**Headless Haiku test, 2026-12-17.** The same 24×16 painting brief run through Claude Code `claude -p --model haiku` (resolved to `claude-haiku-5-5`) with only `Read`/`Write`, following `cinnabar-sprite` + `claude-painter` + the craft rules: blockout `v1.svg` in 90s, one look-critique pass to `v2.svg` in 32s, second look pass verdict SHIP in 10s — **2m12s of Claude calls**, $0.0325 list-price estimate on her subscription, 0 permission denials. `v2` was printed via `sprite_from_svg.py` to `scripts/painting-02.json`, published as **`assets/painting-02/`** (all checks pass, replay complete), committed `cb223ab`, and added to the gallery. Versus DeepSeek's `painting-01`: 32.7 minutes, 29 steps, $0.122243 list. This is the concrete case for K50's Claude Code default and the `cinnabar author` command.
**Her choices for the next slice, 2026-12-17:** build `cinnabar author --with claude-code` first; default the model Sonnet for actors and Haiku for props; the viewer's v1 is read-only and git-pulled. See K51.
**`cinnabar author` built, 2026-12-17.** `cinnabar author --sitting <def.json> --asset <id> --palette <palette> --log <log>` drives `claude -p --model <sonnet|haiku> --output-format json --permission-mode acceptEdits --allowedTools Read,Write` from the repo root for a blockout pass and up to `--rounds` (default 2) `--resume` revision passes, previews each `vN.svg` through `tools/sprite_from_svg.py`, prints the final SVG into `scripts/<asset>.json` and runs Cinnabar's real scripted sitting, gate, log and publish. The manifest and `sitting.start` record the resolved model instead of `"scripted"` and an `author` block (tool, model, session id, revisions, `total_cost_usd` with `cost_basis: list`). A printer refusal mid-way becomes a fix pass; a refused final drawing is an error and publishes nothing. Tested offline with a fake harness and printer (`tests/author.rs`, 9 tests) plus one test against the real printer.
**Live run, 2026-12-17:** an agent-written 16×16 prop smoke brief (`sittings/stool-01/sitting.json`, sitting `s-stool-01` → `stool-01`) with Haiku: 3 passes (2 revisions), session `0e986f63-b27f-4d6b-a049-5ca35d67c0f5`, $0.034472 list, 44 rects, replay complete. C1/C2/C3/C9 pass, **C5 FAIL** — dominant `clay_3` (luminance 90) is 13 from the ground ramp's 14–77 and needs 15; committed with its failing manifest as evidence (K39). Her verdict on `stool-01`, 2026-12-17: *"that doesnt really look like a stool it looks like a weird crab with a big dome. maybe like a nautelous or howeber u spell them lol."* K52.


**Her judgement of `amanda-04`, 2026-12-16** (DeepSeek V4.1 Flash, 23 steps, $0.045978 list / $0.027587 Go allowance): *"she looks OK im not gonna say great. decent enough. for a chraacter that has no real descirption - its not bad. i think if i were to have a whole design idea for what she looked like, i'd be upset. but its doing ok for very little design direction."* Her words, not a paraphrase.

**First live sitting ran 2026-12-16** (`s-smoke-lantern-04`, an agent-written 16x16 lantern smoke brief, not hers): 8 steps, ended `max_steps` before publish; C1/C2/C3/C5 passed, C9 failed because nothing was published. 59,984 prompt / 13,956 completion tokens; API `list_cost` $0.013646, `allowance` $0.008187, `cost` $0; our independent rate-card estimate matched the API's list cost to 1e-7 on every step. Prompt caching was active. Live notes: a generic/missing User-Agent gets Cloudflare 1010 and a missing `x-opencode-session` gets 400 (both fixed); one transient 503. **Still open:** the real brief/asset for milestone 2's sitting, enough `max_steps` to finish, and her verdict on the asset. K48.

---

## 3. The steering surface

**Deliverable.** A small web page: the canvas at game scale, the last screens of the log, the gate failures, and a note
box. Notes go into the queue (K4, [`SPEC.md`](SPEC.md) § The steering queue).

**Acceptance.**

- A note dropped mid-sitting shows in the log as consumed at a named step, and the next step visibly differs.
- Dropping a note does not pause the run, and does not slow it to a crawl.
- A note dropped after the sitting ends is held for the next one rather than lost.

**Status, 2026-12-17 — pulled forward after `cinnabar author`.** Her choice for v1 (K51): **read-only and git-pulled** — the potato serves the asset library and sitting log tails to the tailnet, assets arrive by `git pull`, no remote run trigger in v1. `out/gallery.html` is the static prototype. The note box and run queue wait for a later slice.

**Viewer v1 built, 2026-12-17 (K53).** `cinnabar serve` — read-only, server-rendered, on axum, loopback `127.0.0.1:8898`, `--allow-host` for the tailnet name: `/` gallery, `/assets/{id}`, `/sittings`, `/sittings/{name}` log tail, `/healthz`. GET only. Tested over a real socket (`tests/viewer.rs`, 6 tests) and run locally against the real library and logs. Not deployed to the potato yet; the note box and run queue wait for the next slice.

**Viewer deploy shape built, 2026-12-18 (K55).** `Dockerfile` (two stages, distroless cc, `option_env!` version stamp, `HEALTHCHECK` running `cinnabar doctor --probe`), `cinnabar doctor` (file checks and `--probe`, `tests/doctor.rs` 6 tests), `/healthz` answering `{"status":"ok","version":"r...."}`, `docker-compose.yml` with host networking and the tailnet name from `.env`, `deploy/cinnabar.env.example`, and `.github/workflows/docker-publish.yml` (amd64 and arm64 built natively, Trivy scan, `:latest` moved after it). The image was built and driven locally (healthz stamp, gallery, `doctor`, `doctor --probe`) and the workflow checked with actionlint, but **nothing is deployed to the potato yet** and no published run of the workflow has happened.

---

## 4. Batch

**Deliverable.** Given a list of asset ids from one brief, run a sitting each, in sequence, unattended, over hours.
Stops a repeated failure rather than grinding on it. Writes a summary.

**Acceptance.**

- An overnight run of five assets produces five logs, five manifests, and a pass/fail summary.
- One deliberate failure does not stop the rest.
- The clock and the money spent are both reported.
- Nothing needs her laptop open. (Real deployment may be milestone 6; a local run with the lid shut is enough here.)

---

## 5. The map room

**Deliverable.** Layout ingestion from her `layout.png`, the mask, `brush`, `wash`, `dither`, `compose`, `grade`, and
checks C6, C7, C8, C10. `render` stays off.

**Acceptance.**

- One small map — a yard, not a valley — passes C6 and C7, and *she* agrees it is the place in her sketch.
- A sprite published in milestone 1 is composed onto it, and one is dragged on by hand and appears in the log as her op.
- C10's orphan-detail report names at least one real instance in a deliberately wrong layout. If it never fires on a
  place that is wrong, it is not working.

**Do not** attempt the map room with the crafts from milestone 1 alone; it needs the batch loop to iterate a canvas this
size.

---

## 6. Deploy

**Status, 2026-12-18 — installed on the potato, and the homelab and Meridian halves are done; the rest of milestone 6 is open.** Deployed at `~/Cinnabar`, live `r134.ee56983` (installed `r132.e40825b`, then the first watcher update moved it), pinned by digest, `/healthz` and the gallery answering over `tailscale serve` on 8898, `doctor` clean, the watcher and backup timers installed, Meridian tile/target/observed timer in with one restart pressed and audited. Homelab repo PR #22 is merged (`13abfbe`) and the potato's `~/homelab` pulled, so the page, README and boot health check are on the box; Meridian #45 is closed. Still to do: the `cinnabar-backups` bucket and `r2cinnabar` remote (O9, hers), a rollback drill with a deliberately broken image, the pain test (kill the container mid-sitting), a reboot test, syncing the laptop's logs to the box so `/sittings` is not empty, and a first real sitting with the laptop shut — milestone 4's proof.



**Deliverable.** The binary on the homelab, as a service, with the web surface reachable on the tailnet and backups
running. See [`DEPLOY.md`](DEPLOY.md).

**Acceptance.**

- It survives a reboot and comes back without help.
- A hung process is caught and restarted rather than sitting there (the watchdog shape described in `DEPLOY.md`).
- A sitting completes while her laptop is shut and she is asleep.
- The disk does not grow without bound, and the irreplaceable part — the logs — is backed up.

---

## Definition of done, for every milestone

- Committed, in small commits, to `main`.
- `RULES.md` honoured: the log replays, nothing computes the result, the gate was not relaxed.
- The tree is clean.
- What was learned is written down here or in [`DECISIONS.md`](DECISIONS.md) — including what was wrong.
