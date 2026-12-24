# Deploy

How this is meant to run: as a **service on an always-on box at home**, reached over a private mesh network, doing its
work unattended.

This document describes the **shape**, not anybody's infrastructure. Hostnames, addresses, ports and paths are filled in
from wherever it actually lands. The reserved values so far are in [`PLAN.md`](PLAN.md) § Intake. It is also not
permission to deploy — deploying is a separate, deliberate act that Autumn asks for; see `AGENTS.md` § Boundaries.

Her words on why it leaves the laptop at all:

> we could let it rip there in quiet. that way it can run for a long time and i dont have to keep my laptop open. we dev
> it on the laptop, but then we ship it to the homelab.

## Why a small box is enough

The workload is HTTP calls to a model and pixel arithmetic. There is no training, no inference on the box, no GPU. A map
that takes a minute to grade is not a problem. **Do not optimise for compute here** — it is not the constraint.

The constraints are storage, uptime and supervision, in that order.

## The service shape

**Settled 2026-12-07 (K27): a digest-pinned container plus a host-side update watcher**, which is the shape every other
service on the box already has — Meridian, Harbor, Sepia, Pixelsort. An earlier draft of this file preferred a bare
systemd binary. It was simpler to describe and worse to operate: it would have been the only service on the box with no
pinned artefact, no snapshot-before-update and no rollback, and the difference would only show up on the night an
update went wrong.

The properties that matter, and where they come from:

| Property | Setting | Why |
|---|---|---|
| **Image pinned by digest** | `ghcr.io/autumnsgrove/cinnabar@sha256:…` in `~/Cinnabar/.env` | `:latest` is a floating tag; a digest is the thing that was scanned and tested |
| **The box never builds** | no `build:` key in the deployed compose file | a cold build on a small board peaks near the swap ceiling; CI builds, the box pulls |
| **Restart** | `restart: always` | not `unless-stopped`: a container that has ever been sent a signal counts as manually stopped and would stay down after a reboot |
| **Health** | the image's own `HEALTHCHECK` runs `cinnabar doctor --probe` | a distroless image has no shell and no curl, so the binary has to ask itself. Built 2026-12-18: `/healthz` answers `{"status":"ok","version":"r<count>.<sha>"}` and the probe is one GET with a 5 s timeout |
| **Not root** | `user: "1000:1000"`, `read_only: true`, `cap_drop: [ALL]`, `no-new-privileges`, tmpfs `/tmp` | a root-run update leaves root-owned files that break the next one, and every writable path has to be a mount |
| **Memory cap** | `mem_limit: 128m`, `memswap_limit: 192m` | house standard 2.17 (issue #4): measured idle baseline 2.5 MiB; a runaway viewer dies instead of taking the 2 GB board down with it |
| **One binary, one subcommand** | `cinnabar serve` (read-only v1; no `--steer` flag exists yet) | the same shape as everything else on the box |
| **Loopback only** | `127.0.0.1:8898` with `network_mode: host`, no published port | the Sepia and Glimmer shape: the container's loopback is the potato's, so the bind stays literally true; see the next section |

Two consequences worth stating plainly, because they are where this differs from a web app:

- **A sitting is not a request.** A container restart is safe between sittings and is *not* something to do mid-sitting:
  the log would end without a `sitting.end`, and by `RULES.md` rule 3 that is a failed sitting, not a pause. The watcher
  waits for the sitting to be idle before it recreates the container, bounded, and reports `skipped` if it never is.
- **The restart is the watchdog.** There is no `Type=notify` here; the container's health check plus `restart: always` is
  what turns a hang into a restart. That is weaker than a systemd watchdog on a hung socket, so the app has to be honest
  about liveness: a sitting blocked on a provider call still answers `/healthz`, and a sitting that has gone quiet for
  longer than its own deadline fails itself and logs it. Milestone 4's overnight batch is the proof of this, not a unit
  file.

## The web surface

The steering surface is for **looking and steering**, not for painting. She drags a finished sprite; she does not draw
in a browser. It arrives at milestone 3; until then the binary is a CLI and there is no port to publish.

- Listen on **loopback only**, `127.0.0.1:8898` in the container's published port, and let `tailscale serve` put it on
  the tailnet. **Never `0.0.0.0`**: it claims the interface `serve` also wants, and whichever starts first after a
  reboot wins.
- **8898 is reserved and recorded** in the homelab's README port map. A port picked in a config file becomes a collision
  in six months.
- Register it on the host's front door (a Meridian tile, a post-boot check), so it is one URL and one status dot like
  everything else. Issue
  [#45](https://github.com/AutumnsGrove/Meridian/issues/45) carries the snippets, written at planning time.
- Refuse a request whose `Host` is not the tailnet name or loopback, and a state-changing request whose `Origin` does
  not match. `/healthz` is exempt, or the tile and the probe cannot reach it.

**As built (K53, K55):** `cinnabar serve --bind 127.0.0.1:8898 --assets /assets --logs /data --palette /palettes/dusk-salvage.json --allow-host $CINNABAR_ALLOW_HOST` in `docker-compose.yml`, host networking, assets and palettes mounted read-only from the checkout. In the repo: `cinnabar serve --bind 127.0.0.1:8898 --assets assets --logs data --allow-host <tailnet-name>`.
Loopback is always allowed; the tailnet name is passed on the command line rather than written into the repo, and a
request whose `Host` is anything else is refused with 403 (`/healthz` is exempt). The v1 surface is read-only — GET
routes only, no state-changing request exists yet — so the `Origin` rule waits for the note box or a run trigger.

## Building, and the one place it happens

**CI builds. The box never does.** A GitHub Actions run on `main` produces a multi-arch image
(`linux/amd64,linux/arm64`), scans it, and moves `:latest` **after** the scan passes; the watcher only ever resolves a
`sha256` digest. That settles the cross-compiling question this file used to leave open: there is no laptop build and no
box build to drift apart, because neither is the artefact.

The laptop still builds for development (`cargo run`, `make check`), and that build is never the thing deployed.

**As built (K55, 2026-12-18):** `Dockerfile` is two stages, `rust:1.100.1-slim-bookworm` with `cmake` and
`gcr.io/distroless/cc-debian12:nonroot` to run — the Debian release is matched on purpose because the binary links
glibc, and `cmake` is there because `aws-lc-sys` under reqwest's rustls is C. `.github/workflows/docker-publish.yml`
compiles each architecture on its own runner (amd64 on `ubuntu-latest`, arm64 on `ubuntu-24.04-arm`, no cross C
toolchain — see `RUST-NOTES.md` 4), pushes by digest, assembles the manifest, scans arm64 with Trivy, and only then
moves `:latest`. Its run summary prints the pinned reference for `.env`. `.github/workflows/ci.yml` also builds the
image on every PR and drives the container (exact `/healthz` two fields with the `VERSION` stamp, the gallery, the
Host check, `doctor` and `doctor --probe`).

**Built 2026-12-18 (K56):** the host-side update watcher (`deploy/watcher/update.sh`) with
`cinnabar-update.service` and `cinnabar-update.timer`, and the nightly backup script (`deploy/backup/backup.sh`)
with `cinnabar-backup.service` and `cinnabar-backup.timer`. **Not done:** the `cinnabar-backups` bucket and
the `r2cinnabar` rclone remote (O9, hers), a rollback drill with a deliberately broken image, and syncing the
laptop's sitting logs to the box so `/sittings` has something to show.

## Secrets

- The model key lives **outside every repo**, in `~/Cinnabar/.env` with mode `0600`, read by compose as an environment
  variable.
- It never appears in the repo, in `.env.example`, in a log line, in a fixture, or in a command line (a command line is
  visible to every process on the box).
- `cinnabar doctor` reports present, empty or missing — never a value.
- **An agent does not place this key.** Autumn does, and the local path is proven before any credit is spent.

## Storage, which is the real constraint

| What | Size | Kept where |
|---|---|---|
| Sitting logs (JSONL) | small — kilobytes per sitting | `data/`, **backed up** |
| Journals, SQLite | small | `data/`, **backed up** |
| Finished assets | small, and committed | `assets/` in the repo |
| Rendered previews | medium, and regenerable | `out/`, not backed up |
| Scratch canvases mid-sitting | **large** | `sittings/`, not backed up, **pruned on a timer** |

Three rules follow:

1. **The system card is not a workspace.** A big map canvas flushed to scratch on a card will wear it and fill it. Cap
   `sittings/` and prune it.
2. **The logs are the artefact and must be backed up from the first run**, not once it is working. An unbacked-up
   artefact is a thing that exists until it doesn't.
3. **Backups go to Cinnabar's own bucket**, `cinnabar-backups`, created before the first real sitting and never a prefix inside
   somebody else's. JSONL is mirrored as files; SQLite goes through `VACUUM INTO`, never a copy of a live file. 30 days
   kept, and a restore drilled into an empty directory before this counts as done.

## Local development

The laptop runs everything, including model calls if wanted. The one property to preserve: **the loop must behave
identically with no network at all.** A sitting that only works on the box is a sitting whose failure cannot be
reproduced.

That is what milestone 0 in [`PLAN.md`](PLAN.md) is protecting.

## Installing on the potato

As done on 2026-12-18, live at `r134.ee56983` after the first watcher update. The box never builds: the checkout supplies the compose file, the assets and
the palette, the image arrives by digest from GHCR, and the host units are the watcher and the backup.

```bash
git clone https://github.com/AutumnsGrove/cinnabar "$HOME/Cinnabar"
cd "$HOME/Cinnabar"
mkdir -p data update-signal && chmod 700 data && chmod 750 update-signal
cp deploy/cinnabar.env.example .env && chmod 600 .env
$EDITOR .env      # CINNABAR_IMAGE from the docker-publish summary; UID/GID; CINNABAR_ALLOW_HOST
docker compose pull && docker compose up -d
curl -s http://localhost:8898/healthz
docker compose exec cinnabar /cinnabar doctor --assets /assets --logs /data --palette /palettes/dusk-salvage.json
sudo tailscale serve --bg --https=8898 http://127.0.0.1:8898
tailscale serve status | grep 8898

# The host units. @INSTALL_DIR@ is $HOME/Cinnabar, @USER@ is autumn.
INSTALL_DIR="$HOME/Cinnabar"
USER_NAME="$(id -un)"
for f in deploy/systemd/cinnabar-*.service deploy/systemd/cinnabar-*.timer; do
  sed -e "s|@INSTALL_DIR@|$INSTALL_DIR|g" -e "s|@USER@|$USER_NAME|g" "$f" |
    sudo tee "/etc/systemd/system/$(basename "$f")" >/dev/null
done
sudo systemctl daemon-reload
sudo systemctl enable --now cinnabar-update.timer cinnabar-backup.timer
```

The answer is exactly `{"status":"ok","version":"r...."}`. `tailscale serve --bg --https=8898 http://...` is the
house form: `--bg 8898` alone reads `8898` as the target and serves it on 443, taking over whatever the root already
proxies. The URL is `https://lepotato.taild95077.ts.net:8898`.

## Updating

The container never touches Docker. An update is a host oneshot that resolves the newest digest from
GHCR, pins it in `.env`, pulls, recreates, and polls the image's own `HEALTHCHECK` (`cinnabar doctor
--probe`); if the new image never becomes healthy the previous digest and the `data/` log copy go back
and the container is recreated from them (K27).

```bash
sudo systemctl start cinnabar-update.service   # update to the newest image now
cat ~/Cinnabar/update-signal/result            # {"status":"ok|failed|skipped", ...}
cat ~/Cinnabar/update-signal/available         # current/latest digests and when they were checked
journalctl -u cinnabar-update.service -n 30 --no-pager
```

Three ways in, one path: **Meridian's Update action** on the tile (it starts the same unit),
`cinnabar-update.timer` hourly as a backstop (which is also what updates the checkout by `git pull
--ff-only`, so assets and the palette arrive without a new image), or the hand above. The script holds
a lock, so a second start says so and exits. The `git pull` is why the first update after a docs-only
commit still matters: the viewer reads `assets/` and `palettes/` from the checkout.

## Backups

`cinnabar-backup.timer` runs `deploy/backup/backup.sh` at 03:40 board time and mirrors `data/*.jsonl`
to the project's own R2 bucket, `cinnabar-backups`, with `rclone copy` (never sync) and a read-back of
one object; one receipt line per run lands in `data/backups/receipts.jsonl`. It records `skipped` and
exits 0 while `data/` has no logs, which is the state today: the logs are produced on the laptop and
have not been synced to the box yet. **The bucket and the scoped rclone remote `r2cinnabar` do not
exist** (O9 — hers), so the first run with logs in `data/` will fail with that sentence until she
creates them.

## A deploy checklist

For whoever does it, once asked:

- [ ] 8898 still free on the host, and the README port map row stops saying "reserved"
- [ ] `~/Cinnabar/` with `data/`, `sittings/`, `out/`, `update-signal/`, and a `.env` at mode `0600` holding the pinned
      digest
- [ ] The key file present, mode `0600`, owned by the right user
- [ ] `docker compose up -d` serves `/healthz` on loopback with the two fields and a `version` of `r<count>.<sha>`
- [ ] `cinnabar doctor` passes on the box and names each check (the container path flags are in the Installing section above)
- [ ] A sitting completes with **no network**, and a replay of its log reproduces the canvas hash
- [ ] The pain test: kill the container mid-sitting, watch it come back, and confirm the interrupted log is readable and
      says what happened
- [ ] Reboot the host, confirm it returns without help
- [ ] The watcher takes a real update end to end, and a deliberately broken image is rolled back with the pinned digest
      and the snapshot restored — `update-signal/result` valid JSON on both paths
- [ ] One real sitting completes with the laptop shut
- [ ] `sittings/` pruned by its timer, and the disk flat over a week
- [ ] The backup verified by **restoring a log and a journal from it**, not by watching a timer fire
