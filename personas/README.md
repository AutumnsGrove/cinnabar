# Personas

The two artist prefixes. A persona is the system prompt for a sitting, read from its file at the start, and it is hashed into the log and the
manifest (K47), because changing one changes the art and the difference should be attributable.

| File | Room | Used by |
|---|---|---|
| [`sprite-painter.md`](sprite-painter.md) | sprite | every small asset: props, characters, machines, buildings |
| [`map-painter.md`](map-painter.md) | map | every place |

They are genuinely different instructions and are not interchangeable. A single prefix covering both would have to say
"you are painting one small object and every pixel is a decision" and "you are painting a place and the layout is not
yours" at once, and the result is the thing this project exists to avoid: one prompt for everything, producing
something plausible at a glance.

## Rules for changing a persona

- **It is a prompt, so it is an experiment.** Change one thing at a time, or the result is not attributable.
- **It is hashed.** The log records which persona version painted an asset, so a bad run can be traced to a prompt
  rather than to a mystery.
- **It may not contradict `RULES.md`.** A persona cannot grant a tool, relax the gate, or offer a shortcut the spec
  says does not exist. If a persona needs the rules bent, the rules are wrong and get changed deliberately instead.
- **It describes a job, not a personality.** The painter has no character, no opinions about the player and nothing to
  say. That instinct — a voice that comments on everything — is Rig D84's mistake in a different costume.
