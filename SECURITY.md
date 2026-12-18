# Security

Cinnabar is a single-user tool that runs on one box at home, reached over a private mesh network. There are no accounts,
no session cookies and no third-party scripts. That is the design, not an oversight, and it shapes what a security
report can be about.

## Reporting privately

**Use [GitHub's private vulnerability reporting](https://github.com/AutumnsGrove/cinnabar/security/advisories/new)** on
this repository. If that is unavailable, write to <autumn@grove.place>.

Please do not open a public issue for a vulnerability, and do not include a working key, a real sitting log or a copy of
the palette's provenance data in a report. A description and a reproduction against synthetic data is enough.

What to expect: an acknowledgement within about a week, an honest answer about whether it is in scope, and a fix in
`main` with a regression test that was seen failing first. There is no bounty — this is a personal project — and credit
in the changelog unless you would rather not be named.

## What is actually worth attacking

| Asset | Why it matters |
|---|---|
| **The model key** | It is a credential with a bill attached. It lives in `~/Cinnabar/.env` at mode `0600` and never in the repo, a log line, a fixture or a command line |
| **The sitting log** | The artefact this project exists to produce (`RULES.md` rule 2). Losing it is losing the work; forging it is forging the evidence |
| **Published assets and manifests** | They leave this repo by hand into [Rig](https://github.com/AutumnsGrove/rig). A manifest that lies about provenance is worse than no asset |

## In scope

- Escaping the container, or writing outside the mounted data and scratch directories, from a canvas, a brief, a
  persona, a palette or a log file.
- A crafted `briefs/`, `palettes/` or `assets/` file that makes the binary read or write a path it was not given —
  including through a fork, a replay or a manifest.
- A `Host` or `Origin` check that can be bypassed, so that a web page she visits can drive the steering surface, drop a
  note, or start a sitting that spends money.
- A log that can be made to replay to a different canvas than the one that was painted, or an `undo` that can be forged,
  duplicated or replayed to apply something twice.
- The model key reaching a log, an error message, a screenshot, a `/api/status` response or a trace.
- A gate check that can be made to pass on an asset that does not meet it — that is a data-integrity bug here, and it is
  treated as a security one because every later decision is built on the number.

## Out of scope, deliberately

- **No accounts means no account takeover, no password reset and no session fixation.** The tailnet is the access
  control; anything that requires being on the tailnet first is not a vulnerability.
- **The content of what the model paints.** A bad sprite, an odd palette choice or a sitting that wasted money is a
  product problem with a log to read, not a vulnerability.
- **A gate passing on a deliberately wrong asset that is committed as evidence.** `RULES.md` rule 6 says abandoned work
  is kept on purpose; the manifest says which checks failed.
- **Denial of service against yourself, from your own box.** A runaway sitting is bounded by `max_steps` and logged; if
  the bound is wrong, that is a bug report, and a welcome one.

## What this repo will never ask for

The key, a copy of your `.env`, a pasted sitting log from a real brief, or access to the box. If something claiming to
be this project asks for any of those, it is not this project.
