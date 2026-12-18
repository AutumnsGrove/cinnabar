# Rust notes

Reference notes for the person directing this project, not a gate. They exist because Cinnabar is Autumn's first real Rust
project: read a section when it becomes relevant, skip the rest, and nothing here blocks a milestone.

If a note and the compiler disagree, the compiler wins and this file gets fixed in the same commit.

---

## 1. How Rust is shaped, if you are coming from Python, TypeScript or Go

The one thing that surprises everybody: **the standard library is small on purpose.** Go ships an HTTP server, a JSON
encoder, TLS, a SQL driver interface and a time formatter in `std`. Rust ships the language, threads, files, and not
much else. HTTP, JSON, TLS, SQL and logging are all crates. That is why [`STACK.md`](../STACK.md) has eleven rows where
a Go project would have three: the crates are the batteries, and each one is a thing we chose and must maintain.

| Piece | Go | Rust |
|---|---|---|
| Code sharing | modules + `go get` | **crates** from crates.io, `Cargo.toml` + a committed `Cargo.lock` |
| Nouns | package | **crate**; a *binary* crate is `src/main.rs`, a *library* crate is `src/lib.rs` |
| Import | `import "net/http"` | `use std::fs;` / `use clap::Parser;` |
| Interfaces | implicit, structural, at the call site | **traits**, implemented explicitly with `impl Trait for Type`, checked at compile time |
| Generator of code | `go generate`, hand-written | **derive macros**: `#[derive(Debug, Clone)]` writes impls for you at compile time |
| Cleanup | `defer f.Close()` | **`Drop`**, or a guard struct; runs when a value leaves scope |
| Errors | `if err != nil { return err }` | `Result<T, E>` and the `?` operator. No exceptions, ever |
| "No value" | `nil` | `Option<T>` — `Some(x)` or `None`. There is no null |
| Concurrency | goroutines + channels | `async`/`await` on a runtime (tokio) for I/O; real threads via `std::thread` |
| Tests | `foo_test.go` beside the code | `#[cfg(test)] mod tests` in the same file, plus `tests/` for integration |
| Formatting | `gofmt`, non-negotiable | `rustfmt`, non-negotiable |
| Linting | `go vet`, `staticcheck` | `clippy`, run as `-D warnings` |

Two habits that transfer directly: tests live next to code, and everything is formatted by one tool.

---

## 2. The concepts, in the order they will bite

### Ownership and borrowing

Rust has no garbage collector. Instead, every value has one owner, and when the owner goes out of scope the value is
freed. You can *borrow* it: `&x` to read, `&mut x` to change, and only one mutable borrow at a time.

What this looks like in practice: you will get a compile error saying a value was moved or borrowed twice, and the fix is
usually "pass a reference" or "clone it". The compiler is not being pedantic, it is showing you a bug that in Go would be
two goroutines writing the same map.

Python/TS analogy: it feels like the interpreter's reference counting, except the checker runs before your program does
and refuses to let you hold a dangling reference.

### `Result`, `?`, and `Option`

There are no exceptions. A function that can fail returns `Result<T, E>`, and `?` propagates the error to the caller.
`Option<T>` is the same idea for "might be nothing".

```rust
fn read_log(path: &Path) -> Result<Vec<Event>, LogError> {
    let text = std::fs::read_to_string(path)?;   // ? returns early on error
    parse_log(&text)                             // the last expression is the return value
}
```

Notes that matter for this project:

- **No `unwrap()` in code that runs unattended.** `unwrap()` panics; a panic in the container is a restart mid-sitting.
  It is fine in tests and in a `main` that has already validated its arguments.
- **Every error we return gets a sentence a person can act on.** The house rule is "log *or* return, never both".
- We build error enums by hand with `impl From` for conversions. `thiserror` and `anyhow` are the popular crates for this;
  neither is in `STACK.md` yet, so neither is in the build. Adding one means adding a row and saying why.

### Traits, `derive`, and why compile times grow

A trait is a set of behaviours (`Serialize` = "this type can be turned into JSON"). `#[derive(Serialize)]` tells a
*procedural macro* to generate that implementation for you.

That generation is real code, and it is why `serde` and `clap` dominate compile times. It is a good trade — you write a
struct, you get a parser — but it is why we do not add crates casually and why milestone 0 links only four.

### Modules, `pub`, and where code lives

Our layout, which is the Rust house shape on the homelab:

```
Cargo.toml
src/main.rs        thin: parse args, call a function, map the error to an exit code
src/lib.rs         the crate's public surface (if there is one)
src/<module>.rs     the actual logic, split by noun: canvas, log, gate, persona, brief
tests/             integration tests that drive the built binary
```

Nothing outside `main.rs` calls `process::exit`. `pub` is the only way something is visible outside its module, so the
`pub` keywords are the API.

### Lifetimes, `Copy`, and `Clone`

You will see `<'a>` in signatures. It means "this returned value borrows from that argument". Most of the time it is
invisible; it shows up when a struct holds a reference. If a lifetime fight starts, the boring fix is to own the data
(`String` rather than `&str`) and move on — this project's data is small.

`Copy` means "cheap to duplicate" (integers, bools, small structs). `Clone` is an explicit `.clone()`. A colour index is
`Copy`; a canvas is not.

### `async`/`await`, and the runtime

`async fn` returns a *future*: a value describing work, which does nothing until something polls it. That something is a
runtime, and ours is tokio, which arrived at milestone 2 with `reqwest`. Milestones 0 and 1 are synchronous on purpose;
the first `.await` is `OpenCodeGo::post`, next to the network call where it earns its keep.

The `Painter` trait is still synchronous. `OpenCodeGo` owns one small tokio runtime and does
`self.runtime.block_on(self.post(...))` inside `step`. That is the bridge between a sync trait and an async client:
`block_on` parks the calling thread until the future finishes. It works because nobody else needs the loop to be
async yet; at milestone 3 the web surface can share a runtime, and the provider can take a handle instead of owning
one.

### `unsafe`

The homelab's rule, and ours: an `unsafe` block needs a comment saying which invariant it relies on, and a test that fails
if that invariant breaks. There is no reason for any in this project's own code.

---

## 3. The crates, one line each

Full reasoning is in [`STACK.md`](../STACK.md); this is the reminder version.

| Crate | Milestone | In one line |
|---|---|---|
| `serde` + `serde_json` | 0 | Turn structs into the JSONL log and back, without hand-quoting anything |
| `sha2` | 0 | Canvas and brief hashes, checkable with `shasum -a 256` |
| `clap` | 0 | One subcommand per verb: `run`, `replay`, `gate`, `snapshot`, `doctor` |
| `png` | 0 | Indexed-colour PNG out, which *is* our palette indices with a header |
| `reqwest` (rustls) | 2 | The model call, with deadlines; settled over `ureq` |
| `rustls` | 2 | TLS in Rust; the point is no OpenSSL in the image |
| `tracing` | 2 | Process logs with spans — "inside sitting s-42, step 17" |
| `tokio` | 2 | The runtime the above needs; arrives with the network, not before |
| `axum` | 3 | Four routes and a note box |
| `rust-embed` | 3 | The SvelteKit build inside the binary, so the image is one process |
| `rusqlite` (`bundled`) | 3 | Journals and the queue; SQLite compiled in, settled over `sqlx` |

---

## 4. The build corner that actually bites

**`bundled` means "needs a C compiler at build time", not "needs a C library at run time".** `rusqlite`'s bundled SQLite,
and the crypto backends under `rustls` (`ring` or `aws-lc-rs`), all contain C or assembly. They compile into the binary, so
the image needs nothing installed — but the machine doing the compiling needs a C toolchain.

**Cross-compiling is the trap.** A static `aarch64-unknown-linux-musl` build with C in it wants a *cross* C toolchain on
the laptop, which is a day of `CC_*` environment variables waiting to happen.

**Our way out, already decided:** CI builds each architecture inside its own container with `docker buildx`. The arm64
build compiles natively in an arm64 build container, so nothing is cross-compiled and no cross toolchain exists. This is
the same decision as "the box never builds": CI produces the digest, the box pulls it.

**As built (2026-12-18, K55):** `docker-publish.yml` runs one build job per architecture on a native runner —
`ubuntu-latest` for amd64, `ubuntu-24.04-arm` for arm64 — each pushing by digest; a third job assembles the manifest.
`--platform=$BUILDPLATFORM` (what Sepia's Go build uses) is not an option here because a cross-built arm64 binary would
need a cross C compiler for `aws-lc-sys`. Two smaller gotchas from the same Dockerfile: the build stage is bookworm to
match `distroless/cc-debian12` (mismatched glibc is a runtime `GLIBC_` symbol error, not a build error), and `cc` rather
than `static` is the distroless base because the binary links glibc and there is no musl build.

---

## 5. Judging a crate, when a new one comes up

1. Could `std` do it? Then use `std`.
2. Last release, and does it build on current Rust?
3. Bus factor: one person, or an organisation (`tokio-rs`, `image-rs`, `RustCrypto`)?
4. How many dependencies does it drag in? `cargo tree -e normal -i <crate>`, and `cargo tree -d` for duplicates.
5. How much `unsafe`, and any C? (`cargo geiger`, and read the README for "requires a C compiler".)
6. Licence — permissive only, enforced by `cargo deny`.
7. Failure modes we care about: timeouts, no silent retries, no panics on malformed input.
8. Then add the `STACK.md` row **in the same commit** as the `cargo add`. A crate with no row is a crate nobody agreed to.

---

## 6. Commands worth knowing

```bash
cargo add serde --features derive   # edit Cargo.toml properly, and bump the lock
cargo tree -d                        # duplicate versions in the tree: usually worth fixing
cargo tree -e normal -i reqwest      # what pulled this in
cargo test                           # unit + integration + doc tests
cargo test -- --nocapture            # see println! output from tests
cargo fmt --check                    # what CI runs
cargo clippy -- -D warnings          # what CI runs
cargo doc --open                     # our own docs, built from /// comments
cargo deny check                     # licences, advisories, bans
cargo audit                          # advisories against the lockfile
cargo llvm-cov --summary-only        # coverage, per module
cargo expand <path>                  # what the macros actually generated (needs cargo-expand)
cargo bloat --release                # what is big in the binary (needs cargo-bloat)
```

---

## 7. Where each idea showed up in the code (milestone 0)

Reference, not a checklist. Each of these is in `src/` now, so you can read the real thing next to the note.

- **Enums that carry data, and `match`.** `log::Body` is one type with eleven shapes (`Op { tool, args, digest }`,
  `Undo { target }`, …). It is a TypeScript discriminated union, or a Go interface plus a type switch, except the
  compiler makes every `match` list *every* variant. Add a twelfth event and each place that forgot it stops compiling,
  which is the point. `#[serde(tag = "type")]` is what turns that enum into the `{"type":"op", …}` lines of the log.
- **`Result` and `?` with our own error.** `error::Error` is a hand-written enum; `.map_err(|e| Error::io(…, e))` adds
  the sentence ("cannot read palette …") before `?` returns it. There is no `thiserror`, by design (section 2).
- **A generic and a trait object, side by side.** `LogWriter<W: Write>` is *generic*: the compiler writes a copy for
  `File` and a copy for `Vec<u8>`, so tests log into memory at no run-time cost. `&mut dyn Painter` is a *trait
  object*: one copy, chosen at run time, exactly Go's interface. The rule of thumb used here: generic when the caller
  picks one type for the whole run (the output), `dyn` when different implementations must be swappable behind one name
  (a script today, a model in milestone 2).
- **`Option::take` and `std::mem::replace`.** Both move a value out of a place and leave something behind. The
  one-step undo is `pending_undo.take()`: it hands over the record *and* leaves `None`, so a second `undo` finds
  nothing. In Go that would be a nil-check and an assignment you could forget; here the move is the operation.
- **`let … else`, and `loop` as an expression.** `let Some(reply) = painter.step(…) else { break "painter_exhausted"; }`
  reads "unpack it or leave", and `let reason = loop { … break "done"; }` makes the way the sitting ended the value of
  the loop itself, so there is no mutable `reason` variable to forget to set.
- **Lints as a to-do list.** With `clippy -D warnings`, an unused function is a build failure. `Canvas::restore` was
  written one commit before anything called it and failed the lint until the undo existed, which is what keeps dead code
  out of the tree.
- **`Drop` cannot report an error.** The `png` crate's `Writer` writes its closing chunk when it is dropped, but a
  destructor has nowhere to send a failure, so it does `let _ = …` and moves on. `render::encode_png` calls `finish()`
  instead, which returns a `Result`. The general shape: when "cleanup" can fail and the failure matters, give it a
  method you call, and treat the `Drop` as the backstop for when you forgot.
- **Rust 2024 reserves `#"` and `##`.** A raw string like `r#"…"#` ends at the first `"#`, and in edition 2024 a stray
  `"##` is a hard error rather than a quiet end. The mask rows in the tests (`"####"`) hit it three times; the fix is
  more hashes on the outside or an escaped string.
- **`Result` inside a `Result`.** `Sitting::assets_text` returns `Result<Result<String, Refusal>>`. The outer one is the
  harness failing (a disk error: stop the sitting); the inner one is the painter asking for something it cannot have (log
  it and carry on). Go would hand you two different `error` values and a convention; here the type says which is which,
  and the caller has to decide with a `match` or a `?` on each layer.
- **`Option<Result<T>>` into `Result<Option<T>>`.** In `replay`, `call.stamp_source().map(|id| load(id)).transpose()?`
  loads a source only if the call has one, and still lets a failed load propagate with `?`. `transpose` is the swap, and
  `map(...)` on its own would have left you with an `Option<Result<…>>` you could not `?` through.
- **`let` chains** (edition 2024): `if let Some(a) = x && a.ok() && let Some(b) = y { … }` reads as one condition instead
  of three nested `if`s. It is why `sitting.rs` can say "a mutating call, and the asset is published" on one line.
- **A child module can add methods to its parent's private struct.** `src/sitting/publish.rs` is `impl Sitting { … }`
  for a struct that is private to `sitting.rs`. A child sees its parent's private items, so the loop stays about the
  loop and the file-touching code lives beside it. The methods are `pub(super)`, meaning "visible to the parent".
- **Each file in `tests/` is its own crate.** That is why shared helpers live in `tests/common/mod.rs` (a `mod.rs`
  folder is not compiled as a test on its own) and why it starts with `#![allow(dead_code)]`: every test crate uses a
  different part of it, so each sees the rest as unused.
- **`#[cfg(test)] impl Manifest { fn sample() }`.** An `impl` block can be test-only, so other modules' tests can build a
  valid `Manifest` without the real code carrying a constructor nobody calls.
- **`/` truncates toward zero; `div_euclid` rounds down.** For the hue just below red, `-60 / 255` is `0` and
  `(-60).div_euclid(255)` is `-1`, which wraps to 359. Python's `//` already floors, so this is a place where a
  Python-trained instinct is right and C's is not.
- **`#[serde(deny_unknown_fields)]`.** On each tool's argument struct, so `{"colour": "rust"}` is refused instead of
  silently dropped. A default that hides a typo would paint a different picture from the one the painter meant.
- **`std::process::Command` instead of a subprocess crate.** `cinnabar author` shells out to `claude -p` and to
  `python3 tools/sprite_from_svg.py`, which is `Command::new(...)`, args, piped stdin, `wait_with_output()` — the
  standard library already covers it, so there is no `duct` or `xshell` dependency (section 3 stays the crate list).
  The gotcha: write the prompt to `child.stdin.take()`, then let that handle drop **before** `wait_with_output()`.
  The child reads stdin until EOF, and a still-open handle in the parent deadlocks the call. A blocking `Command` is
  fine here because `author` is a one-shot CLI path, not inside the async provider runtime.
- **Traits for the outside world, so the loop can be tested offline.** `author::Claude` (one drawing pass) and
  `author::Medium` (preview and script) are two small traits. The real types spawn `claude` and python; the test
  types return canned JSON and write `vN.svg` into a temp folder — the whole author loop, provenance and sitting run
  are tested with no network, no subscription and no python, the same shape as `Painter` in milestone 0.
- **Boxing one variant to keep an enum small.** Adding `author: Option<Author>` to `log::Body::SittingStart` tripped
  `clippy::large_enum_variant` (the variant grew to 424 bytes, well past the next largest). `Option<Box<Author>>`
  keeps the enum near the same size and costs one heap allocation on the rare event that carries an author. The
  manifest's `Option<Author>` is not in an enum, so it stays unboxed.
- **`#[serde(default)]` plus `skip_serializing_if` on new optional fields.** Every log and manifest written before
  the author block still deserializes, and new ones omit the field when it is `None` — the same move as
  `persona_hash` in K47. `#[serde(flatten)]` on `Script` lets `"author"` sit at the top of a script JSON and be
  read into `Definition.author` without a wrapper object.
- **axum's `State`, extractors and one middleware.** `Router::with_state(viewer)` hands every handler a clone of the
  `Viewer` (paths, `Arc<Palette>`, allowed hosts); `Path(id)` and `Query(lines)` pull the route parameter and query
  string out of the request, and a handler returns anything that implements `IntoResponse` (`Html`, `(StatusCode,
  String)`, `([(header::CONTENT_TYPE, …)], Vec<u8>)` for the PNG). The `Host` check is a `middleware::from_fn_with_state`
  layer, so it runs before every route except the one path it exempts — no handler can forget it. axum 0.8 writes route
  parameters as `{id}`, not the old `:id`; a `:id` is a literal path in 0.8.
- **A runtime built by hand, not `#[tokio::main]`.** The binary is sync `main` returning `ExitCode`, so `serve` builds its
  own `tokio::runtime::Builder` like the provider does, `block_on`s `TcpListener::bind`, then `block_on`s
  `axum::serve(...)`. That keeps the `macros` feature and the `#[tokio::main]` attribute out of `main.rs` and means the
  crate is one shape everywhere. `axum::serve` needs tokio's `net` feature for the listener.
- **Testing a server without a client crate.** `tests/viewer.rs` binds `127.0.0.1:0` (the OS picks a free port), reads the
  address back from `local_addr()`, spawns `axum::serve` on the runtime, and talks HTTP/1.1 over a plain
  `std::net::TcpStream` (`Connection: close`, split on the first blank line). No test HTTP client, no dev-dependency, and
  the tests exercise the real routing, headers and status codes.
- **Formatting numbers without Python's `:g`.** Rust's `{:g}` does not exist; `num()` formats to three decimals and
  trims trailing zeros (`0.0509…` → `0.051`, `0.1` → `0.1`), which is short enough for a gate chip and honest about
  precision.
- **A std-only HTTP probe.** `doctor --probe` is one `GET /healthz` to loopback, so `src/doctor.rs` opens a
  `std::net::TcpStream` with 5 s read/write timeouts and writes the request by hand — no `reqwest`, no tokio runtime,
  no TLS. Because it checks the *reply* (`200` and `"status":"ok"`) and not merely that a socket opened, a hung server
  that accepted the connection still fails the check. `--probe` is what the image's `HEALTHCHECK` runs: distroless has
  no shell and no curl, and the binary is the only thing inside that can ask itself.
- **Compile-time build stamps with `option_env!`.** `src/version.rs` does `match option_env!("CINNABAR_VERSION") { Some(v) => v, None => "dev" }` in a `const`. `env!` is the sibling macro that fails the compile when the variable is missing; `option_env!` yields `Option<&'static str>`, so a local `cargo build` needs no env var and an image build (CI passes `VERSION` to the Dockerfile as an env var) bakes in `r<count>.<sha>`. It is a *compile-time* read — the binary answers `/healthz` from a constant, never from the process environment at run time. In Go this is `-ldflags -X`; in Rust no build script or linker flag is needed for a string.
- **A function shadowed by a local of the same name.** `let nav = nav();` at the top of a page function lets the format
  string say `{nav}` while the function `nav()` still exists for the others — the local is found first, and the call on
  the right-hand side is resolved before the binding exists.

---

## 8. What is still open, and what would change our mind

- **`sqlx`** replaces `rusqlite` only if the journal needs something `rusqlite` cannot express. Reopening is a written
  decision, not a lockfile change.
- **`ureq`** replaces `reqwest` only if the model call turns out to be strictly one small request at a time.
- **`thiserror`** would be added the day hand-written `impl From` blocks get repetitive — a row first, then the crate.
- **`proptest` + `arbitrary`** land with the first parser that reads a file, which is milestone 0's log reader.
