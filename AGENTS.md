# AGENTS.md

Guidance for any agent working in this repo. It defers to [`RULES.md`](RULES.md); if the two disagree, `RULES.md` wins
and this file gets fixed.

## About Autumn

She/her, always, in commits, docs and comments. She does not write code here — **this repo is built by an agent, for
her to direct and judge.** She is learning Godot and game-making alongside a project she cares about, so teach the
reasoning behind a choice rather than presenting a finished decision. Do not assume a language: Rust is chosen, and
written down, and that is that.

She is honest about her limits and they are load-bearing: **she cannot draw finished art**, but she can and will draw
rough layouts — boxes, paths, words naming things — on an iPad with a pencil. That sketch is a required input, not a
nicety. See [`docs/BRIEF.md`](docs/BRIEF.md).

## What this is

A studio that makes game assets with a model, a palette, a log and a gate. Two rooms: sprites first, maps later. It runs
on her homelab, unattended, cheaply.

## What this is not

- **Not the game.** The game is [Rig](https://github.com/AutumnsGrove/rig). No game code, no Godot project, no scene files live here.
- **Not a generator.** There is no prompt-to-image button, and adding one is a change of project, not a feature.
- **Not a place to invent design decisions.** Rig owns the game's design. This tool implements the constraints Rig has
  already recorded, and when it needs a new one it asks rather than assumes.

## Where to start

1. Read [`README.md`](README.md), then [`RULES.md`](RULES.md).
2. Read [`docs/SPEC.md`](docs/SPEC.md) — that is the thing being built.
3. Read [`docs/ROOMS.md`](docs/ROOMS.md) for the tool surfaces, and [`docs/BRIEF.md`](docs/BRIEF.md) for the inputs.
4. Work [`docs/PLAN.md`](docs/PLAN.md) from milestone 0. **Do not start with a model.** The intake sheet at the top of
   it is already filled — the deploy shape, the port and the backup target are settled there and in [`docs/DECISIONS.md`](docs/DECISIONS.md);
   do not re-litigate them on deploy day.

Milestone 0 is the loop with a scripted painter: no network, no tokens, no model. If the loop, the log and the undo are
not exactly right there, everything after them is built on something that only appears to work.

## Teaching mode

Cinnabar is Autumn's first Rust project, the way [`her-go`](https://github.com/AutumnsGrove/her-go) was how she learned Go.
The code is the priority and the learning is the bonus, so **nothing here gates progress**: no quizzes, no withheld code,
no waiting for an answer, no "I'll let you do this one" without also offering to do it.

- **Explain a choice as it is made**, in a few sentences: what the Rust concept is, its Python/TypeScript/Go equivalent,
  and the gotcha. She knows how to program; she is learning Rust.
- **When a crate or an idiom appears for the first time**, say why this instead of the alternative, and say where you are
  unsure. That reasoning goes into [`STACK.md`](STACK.md) or [`docs/RUST-NOTES.md`](docs/RUST-NOTES.md), not only into the
  chat — a decision that lives in a conversation is lost by the next session.
- **Comments explain why Rust does it this way**, never what the line does.
- **If she asks "why?"**, go deep. That is the moment the teaching is for.
- **Keep [`docs/RUST-NOTES.md`](docs/RUST-NOTES.md) honest.** A note that the code has made stale is fixed in the same
  commit. The file is reference, not a checklist, and it is not required reading to start a milestone.
- **Offer, do not require.** After a pattern has appeared two or three times, offer the next instance as hers to try; if
  she declines, just write it and keep moving.

## The rules that are never relaxed

- **Commit often, very often**, including while planning. See `RULES.md` rule 1.
- **The log replays exactly.** Every mutation is an event, including refusals and undos. See rule 2.
- **No tool computes the result.** No cleanup, no autopalette, no generate. See rule 4.
- **Never write Autumn's opinions for her.** See rule 9.
- **Drive the thing before claiming it works.** See rule 7.
- **Leave the tree clean.** See rule 8.

## Conventions

**Rust.** A single binary plus a small web surface for steering, shipped as a digest-pinned container the host supervises
with its update watcher (K27) — see [`docs/DEPLOY.md`](docs/DEPLOY.md).

**Conventional Commits**, `type(scope): subject`. Lowercase type and scope, present tense, imperative, under 50
characters, no full stop. Commit as `Autumn Brown <autumn@grove.place>`.

Scopes in this project's own vocabulary:

| Scope | Covers |
|---|---|
| `loop` | the harness, stepping, the queue |
| `log` | events, replay, forking |
| `room` | sprite room, map room |
| `tools` | the tool surface and their implementations |
| `gate` | checks and measurements |
| `canvas` | pixels, palette, asset I/O |
| `web` | the steering surface |
| `deploy` | systemd, Compose, the homelab |
| `spec` | documents that describe the above |
| `plan` | milestones and order |
| `skill` | harness-facing skills and the glue they use |

Commits go **straight to `main`**. There is no branch or pull request while this is a solo loop with an agent — Rig's
standing arrangement for sandbox work, and it applies here until Autumn says otherwise.

**Driving the studio from a harness.** An LLM harness drives the studio through the skills in
[`.agents/skills/`](.agents/skills/) (`.claude/skills` links to the same folder for Claude Code):

- `cinnabar-sprite` — paint and publish one asset via a pixel-grid SVG and a scripted sitting.
- `claude-painter` — hand the drawing to Claude Code's Opus with `claude -p`, then `--resume`.

The SVG printer they use is [`tools/sprite_from_svg.py`](tools/sprite_from_svg.py). It is a medium's
printer, not a tool that computes a result (rule 4): it refuses off-palette colours, fractional
geometry and anything that is not an integer `<rect>`. The sitting it emits is scripted, so a
manifest says `"model": "scripted"` until milestone 2's provider exists (K45).

## Boundaries

- **Do not touch `../rig`.** It is a different repo with its own history. If this tool reveals something Rig's design
  got wrong, report it — do not edit it.
- **Do not touch the homelab repo or the potato** without asking. Deployment is a separate, deliberate act; the deploy
  documents describe the shape, not permission to run it.
- **Do not spend money.** No API credits, no hosted model calls, no subscriptions are made by an agent. A model key is
  Autumn's to place, and the local path is proven before any credit is spent (a lesson Rig paid for).

## How to verify a change

- The loop: run a scripted sitting twice and diff the outputs. They must be identical.
- The log: replay from the log and compare pixel hashes against the live canvas.
- The undo: replay a sitting containing an undo and confirm the canvas matches the state at the moment before it.
- A tool: call it, look at the canvas, and state what changed in numbers.
- The gate: run it against a deliberately broken asset and confirm it fails.

Never "it builds". A build is the beginning of verification here, not the end.
