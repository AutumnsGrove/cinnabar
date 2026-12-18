---
name: claude-painter
description: >
  Hand a drawing to Claude Code's Opus from the command line with `claude -p`, capture the session
  id, and iterate by resuming or forking the same session. Use when a harness wants Opus to author
  or revise an SVG/vector/pixel-grid drawing, or when asked to "ask Opus to draw/make art".
license: MIT
---

# Claude as a painter (`claude -p`)

Claude Code's Opus is good at turning an art brief into precise SVG geometry, reading its own
rendered PNG, and revising from specific critique. Driving it with `claude -p` uses her Claude Code
subscription (claude.ai auth): no API key, no `.env`, nothing to place. Verified on CLI `2.1.309`,
2026-12-15: `--model opus` resolved to `claude-opus-5-5`.

Check first:

```sh
claude --version
claude auth status   # expect "loggedIn": true and a claude.ai subscription
```

If it is not logged in, stop and tell her — do not offer API keys or paid calls.

## One piece, one session — keep the session id

Write the prompt to a file and pipe it on **stdin**. The `--tools`/`--allowedTools` options are
variadic and will swallow a positional prompt argument, which fails with "Input must be provided".

```sh
claude -p --model opus --output-format json \
  --permission-mode acceptEdits \
  --allowedTools "Read,Write" \
  --add-dir /path/to/read-only/dirs \
  < prompt.txt > reply.json
```

- Run it in the working directory where the SVG should be written: `acceptEdits` permits writes
  there. Folders outside cwd need `--add-dir` (both to write and to read the palette/persona).
- stdout is one JSON object: `.result` is the final text, `.session_id` is what you resume. Save it
  (`jq -r .session_id reply.json > sid`). `.num_turns` and `.permission_denials` are useful when a
  write silently does not happen — always check the file exists.
- For drawing keep the tool surface to `Read,Write`. Bash would let it script the drawing instead
  of making pixel decisions (Cinnabar rule 4); grant it only when you mean it.
- `--output-format stream-json` exists for streaming; `--json-schema` can force a shape for
  non-drawing structured replies; `--max-budget-usd` bounds a call. Not exercised here.

## Show it what it made

Claude Code's `Read` tool is multimodal. After rendering the drawing to PNG (for Cinnabar sprites:
`python3 tools/sprite_from_svg.py preview …`), resume and tell it to read the images — zoom,
true-size frame, and a lineup against existing assets if you have one. It describes accurately and
its critique tends to be specific and right ("the two-panel hatch looks like a filing-cabinet
drawer", "at 1:1 it is a dark slate blob").

Ask for each revision as a **new file** (`v2.svg`), never over `v1.svg`: the versions are the
iteration history and her way to compare them.

## Resume and fork

```sh
printf '%s' "Read /path/v1-zoom.png and /path/v1-frame.png. Critique it, then write /path/v2.svg …" \
  | claude -p --model opus --resume "$(cat sid)" --output-format json \
      --permission-mode acceptEdits --allowedTools "Read,Write" --add-dir /path/to/read-only/dirs
```

- `--resume <session-id>` continues the same conversation with all prior context (verified: a
  word planted in turn one was recalled on resume).
- `--resume <session-id> --fork-session` starts a variant under a new session id — use it when you
  want two alternative directions from the same context instead of overwriting one.
- `--session-id <uuid>` names a new session up front; `--no-session-persistence` makes a one-off
  call that cannot be resumed (its `session_id` is then useless).
- Sessions persist under `~/.claude/projects/<slug>/` and can also be opened by hand with
  `claude --resume` in that directory if she wants to look or take over.

## Cost, and what to tell her

- A fresh session loads a large cached system prompt (the JSON reported ~27k cache-creation tokens
  for a one-line prompt). **Prefer one resumed session per asset** over a fresh call per revision.
  On the subscription this is quota, not dollars; the JSON's `total_cost_usd` is a list-price
  estimate, not a bill.
- Think of it as a remote painter, not a subagent you give repo access. One job per session: draw,
  look, revise; it does not run Cinnabar, publish assets or commit. You (or the `cinnabar-sprite` skill)
  do that, and you look at the result yourself before trusting a claim of success.
- Keep the medium constraints in every prompt: for pixel art, `viewBox="0 0 W H"`, integer `<rect>`
  only, palette hexes only, transparent background, no code generation.

## Prompt shape that worked

1. Role + the persona file to read (`personas/sprite-painter.md`), and the palette JSON path.
2. The asset: id, kind, size, view, subject, world, and what it must read as at 1:1.
3. The medium constraints, spelled out, and the output path (`…/v1.svg`).
4. "Do not use Bash. Reply with one short line: what you're unsure about."
5. After rendering: "Read these images (zoom, frame, lineup). Judge honestly against the persona —
   what is weakest? Then write a revised `v2.svg` … do not touch v1."
