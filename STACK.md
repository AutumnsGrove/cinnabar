# Stack

Every dependency, and why it is here. **A crate without a row does not get added** — the row is written in the same
commit that adds it to `Cargo.toml`, and the reason has to be a sentence a person can disagree with.

This is the planned list for milestones 0–3, written before the first `cargo add` so the first one is a decision rather
than an accident. A crate is not in `Cargo.toml` until the milestone that needs it, and the version is recorded in
[Landed](#landed) when it arrives, pinned by `Cargo.lock`.

## Runtime

| Crate | Milestone | Licence | Why |
|---|---|---|---|
| `serde`, `serde_json` | 0 | MIT OR Apache-2.0 | The log is JSON Lines and the manifest is JSON. Both are read back by machines and by her, so the format is the interface |
| `sha2` | 0 | MIT OR Apache-2.0 | Canvas hashes, brief and persona hashes — the evidence in milestone 0's acceptance |
| `clap` | 0 | MIT OR Apache-2.0 | `run`, `replay`, `gate`, `snapshot`, `doctor`, `serve`. A subcommand per verb is what makes the deploy checklist checkable |
| `png` | 1 | MIT OR Apache-2.0 | Writing an asset and a preview. Not `image`: it is a decoder zoo with a C option, and this project needs one integer-pixel encoder |
| `tokio` | 2 | MIT | Async runtime for the HTTP surface and the model call. It arrives with `reqwest`, not with the web surface: an async client needs a runtime to run on. Milestones 0–1 stay synchronous, so nothing links it until there is network code to justify it. As landed: `rt-multi-thread` + `time`, one runtime owned by the provider, and the sync `Painter::step` blocks on it |
| `axum` | 3 | MIT | `net/http`-equivalent routing for `/healthz`, the log tail and the note box. Small, and the house shape already includes it |
| `tracing`, `tracing-subscriber` | 2 | MIT | Structured process logs. **Not** the sitting log — that is JSONL on disk and survives the process, which is the whole point of `RULES.md` rule 2 |
| `rust-embed` | 3 | MIT | The SvelteKit build inside the binary, so the container is one process and the image is one file |
| `rusqlite` (`bundled`) | 3 | MIT | Journals and the queue. `bundled` compiles SQLite's C source into the binary, so the image needs no system SQLite and no C library at run time. Settled 2026-12-07 over `sqlx`: one writer and a reader pool is the rule, and the boring binding that makes it obvious beats compile-time-checked queries |
| `reqwest` (no default features, `rustls` + `json`) | 2 | MIT OR Apache-2.0 | The model call. `rustls`, never OpenSSL — an OpenSSL build is a libc and a certificate store in the image. Settled 2026-12-07 over `ureq`: streaming responses, connection reuse across the steps of one sitting, and one runtime shared with the milestone 3 surface are worth more than the smaller dependency. reqwest 0.13 renamed the old `rustls-tls` feature to `rustls`, which brings in `aws-lc-rs` |
| `rustls` | 2 | Apache-2.0 OR ISC OR MIT | Comes with the above; listed because "never OpenSSL" is a rule and this is the crate that makes it true. Landed as rustls 0.23.49 via reqwest's `rustls` feature (with `aws-lc-rs`) |

## Landed

| Crate | Version | Date | Note |
|---|---|---|---|
| `serde` (`derive`) | 1.0.229, now 1.0.230 | 2026-12-08 | Milestone 0; bumped 2026-12-16 because 1.0.229 was yanked |
| `serde_json` | 1.0.157 | 2026-12-08 | Milestone 0 |
| `sha2` | 0.11.3 | 2026-12-08 | Milestone 0. The 0.11 digest is an `Array`, not the old `GenericArray`; hex is written by hand in `hash.rs` rather than relying on a formatting impl |
| `clap` (`derive`) | 4.6.10 | 2026-12-08 | Milestone 0 |
| `png` | 0.18.1 | 2026-12-08 | Milestone 1. Writes the two pictures `look` returns. Its API was read from the unpacked crate source, because Context7 indexes only the `image` crate, which this file declines. `Writer::finish` is used rather than a drop, since a dropped `Writer` swallows a failed final write. MIT OR Apache-2.0, pulls in `simd-adler32` and `zlib-rs` and no C |
| `reqwest` | 0.13.5 | 2026-12-16 | Milestone 2, the provider. `default-features = false`, features `rustls` and `json`; `rustls` not OpenSSL. Pulls `rustls` 0.23.49, `aws-lc-rs` and `aws-lc-sys` (C/assembly, built by `cc`), `hyper`, `quinn` and friends. MIT OR Apache-2.0 |
| `tokio` | 1.54.2 | 2026-12-16 | Milestone 2, with `reqwest`: features `rt-multi-thread` and `time`. One multi-thread runtime owned by `OpenCodeGo`, `block_on` inside the sync `Painter::step`. `net` added 2026-12-17 for the viewer's `TcpListener` |
| `axum` | 0.8.9 | 2026-12-17 | Milestone 3, the viewer (K53). Routing, extractors and one middleware for the Host check; hyper and tower were already in the lock through `reqwest`. MIT. Pulls `axum-core`, `matchit`, `serde_path_to_error`, `serde_urlencoded`, `httpdate`, `mime` |

## Development only

| Crate / tool | Licence | Why |
|---|---|---|
| `proptest`, `arbitrary` | MIT OR Apache-2.0 | Property tests and fuzz seeds for every parser: the log reader, the manifest reader, the brief, the palette |
| `cargo llvm-cov` | MIT OR Apache-2.0 | Per-module coverage floors, never a global percentage |
| `cargo deny` | MIT OR Apache-2.0 | Licences, advisories, duplicates, banned crates. This file is only true if something checks it |
| `cargo audit` | MIT OR Apache-2.0 | Advisories against the lockfile, in CI as well as locally |
| `cargo fuzz` | MIT OR Apache-2.0 | Nightly, optional; the stable path is `proptest` |
| `svelte`, `vite`, `typescript`, `vitest`, `playwright` | MIT | Milestone 3's frontend. Dev-time only: built output is embedded, and no Node exists at runtime |

## Not chosen, and why

- **`sqlx`.** Async, with queries checked against the real schema at compile time — genuinely nice, and it was offered on
  2026-12-07. Declined for `rusqlite`: our data layer is one writer connection and a reader pool with no transaction held
  across a network call, and the synchronous, boring binding makes that rule visible in the code instead of hidden behind
  an async pool. Reopening it is a written decision, not a lockfile change, and it would start from what `rusqlite` could
  not express.
- **`ureq`.** Smaller, blocking, rustls-first, and a legitimate fit for "one POST per step". Declined on 2026-12-07 for
  `reqwest`: streaming responses, connection reuse across a sitting's steps, and one runtime shared with the milestone 3
  surface. If the model call ever turns out to be strictly one small request at a time, this is the row to revisit.
- **`image`.** A general image library for a project that paints integer pixels and writes one PNG. Its decoder surface
  is attack surface we do not read.
- **`sqlite3` / any C SQLite binding.** `CGO`-equivalent build problems in a static musl image, and `bundled` already
  solves it.
- **Any dependency that phones home.** No telemetry crate, no error-reporting service, no analytics. The only outbound
  call in this program is the model provider, and it is a documented exception (K7, O8).
- **`rust-embed` and SvelteKit for the viewer v1.** The read-only viewer is server-rendered HTML with inline CSS and no JavaScript (K53), so there is nothing to embed and no frontend build to run. They wait for a surface that actually needs JS — the note box and run trigger.
- **A subprocess crate (`duct`, `xshell`, `tokio::process`).** `cinnabar author` shells out to `claude -p` and
  `python3 tools/sprite_from_svg.py` with `std::process::Command`: spawn, write the prompt to a piped stdin, drop the
  handle, `wait_with_output()`. That is the whole surface — a crate would only add a wrapper, and `author` is a
  blocking one-shot CLI path outside the async runtime.

## Licence policy

Permissive only — MIT, Apache-2.0, BSD-2/3, ISC, Zlib, MPL-2.0, Unicode-3.0, and CDLA-Permissive-2.0 for the CA root bundle data crate `webpki-root-certs` — enforced by `cargo deny`. A copyleft dependency is a
written decision in [`DECISIONS.md`](docs/DECISIONS.md), not a line in a lockfile: the homelab already has one AGPL
service (Ivy) as a deliberate exception, and this project does not get a second by accident.
