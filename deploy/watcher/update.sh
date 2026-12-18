#!/usr/bin/env bash
#
# Cinnabar's update watcher. Runs on the potato itself, never inside a container, as the deploy user,
# as a systemd oneshot (docs/DEPLOY.md § Updating).
#
# What it does, in order:
#
#   1. Resolve ghcr.io/autumnsgrove/cinnabar:<tag> (default `latest`) to a digest, anonymously, and
#      check the reference against an exact shape before it is written anywhere.
#   2. If that digest is the one pinned in .env, record update-signal/available and stop: nothing new.
#   3. Copy the sitting logs in data/ into data/backups/pre-update/. They are the artefact, and a
#      rollback should put them back with the image. (There is no database yet; when one arrives this
#      is where it gets its proper snapshot.)
#   4. Fast-forward the checkout (`git pull --ff-only`): assets, the palette and docker-compose.yml
#      live in the checkout and arrive by git pull (K51), so an image-only update would leave the
#      viewer reading yesterday's library. --ff-only refuses a diverged checkout rather than inventing
#      a merge on the board.
#   5. Pin the new digest in .env, `docker compose pull`, `docker compose up -d --force-recreate`, then
#      poll the container's own health check (the image's HEALTHCHECK runs `cinnabar doctor --probe`).
#   6. If the new image never becomes healthy, put the previous digest and the log copy back, recreate,
#      and poll again. Either way update-signal/result says what happened.
#
# Started two ways: `sudo systemctl start cinnabar-update.service` (Meridian's Update action, or by
# hand), and cinnabar-update.timer hourly as a backstop. Both do the same thing.
set -euo pipefail

REPO="ghcr.io/autumnsgrove/cinnabar"
REPO_PATH="${REPO#ghcr.io/}"
SERVICE="cinnabar"
DEFAULT_TAG="latest"

# This script lives at <install dir>/deploy/watcher/update.sh. CINNABAR_INSTALL_DIR exists so a test
# can point it at a temporary tree instead of running against the repository.
INSTALL_DIR="${CINNABAR_INSTALL_DIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)}"
ENV_FILE="$INSTALL_DIR/.env"
SIGNAL_DIR="$INSTALL_DIR/update-signal"
DATA_DIR="$INSTALL_DIR/data"
SNAPSHOT_DIR="$DATA_DIR/backups/pre-update"
LOCK_FILE="$INSTALL_DIR/.update-watcher.lock"
AVAILABLE_FILE="$SIGNAL_DIR/available"
RESULT_FILE="$SIGNAL_DIR/result"
CMD_LOG="$SIGNAL_DIR/.last-command.log"

HEALTH_POLLS="${CINNABAR_HEALTH_POLLS:-40}" # x 3 seconds = 120 seconds
HEALTH_SLEEP="${CINNABAR_HEALTH_SLEEP:-3}"

mkdir -p "$SIGNAL_DIR" "$DATA_DIR"
cd "$INSTALL_DIR"

# ---------------------------------------------------------------------------
# helpers

now() { date -u +%Y-%m-%dT%H:%M:%SZ; }

# Write a file atomically: a half-written result or pin is worse than none, because the next run reads it.
atomic_write() { # <path> <content>
	printf '%s\n' "$2" >"$1.tmp"
	mv "$1.tmp" "$1"
}

# Escape text for a JSON string: backslashes and quotes, and every control character becomes a space,
# because one raw tab from Docker's output makes the whole result file unreadable.
json_escape() {
	printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g' | tr '[:cntrl:]' ' '
}

truncate_detail() {
	local text="$1" max=400
	if [ "${#text}" -gt "$max" ]; then
		printf '...%s' "${text: -$max}"
	else
		printf '%s' "$text"
	fi
}

env_get() { # <NAME> <default>
	local v
	v="$(grep "^$1=" "$ENV_FILE" 2>/dev/null | head -1 | cut -d= -f2- || true)"
	printf '%s' "${v:-$2}"
}

set_pinned_image() {
	local value="$1"
	if grep -q '^CINNABAR_IMAGE=' "$ENV_FILE" 2>/dev/null; then
		sed -i.bak "s|^CINNABAR_IMAGE=.*|CINNABAR_IMAGE=$value|" "$ENV_FILE" && rm -f "$ENV_FILE.bak"
	else
		printf 'CINNABAR_IMAGE=%s\n' "$value" >>"$ENV_FILE"
	fi
}

# Only this exact shape is ever accepted as an image reference.
valid_target() {
	[[ "$1" =~ ^ghcr\.io/autumnsgrove/cinnabar@sha256:[0-9a-f]{64}$ ]]
}

short() { # sha256:abcdef... -> abcdef123456
	local d="${1#sha256:}"
	printf '%s' "${d:0:12}"
}

# Ask GHCR (anonymously) which digest the tag points to. Two small requests; the container itself never
# talks to the registry.
resolve_latest_digest() {
	local token headers digest
	token="$(curl -fsS --max-time 15 \
		"https://ghcr.io/token?service=ghcr.io&scope=repository:${REPO_PATH}:pull" 2>>"$CMD_LOG" |
		sed -n 's/.*"token"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')" || true
	[ -n "$token" ] || return 1
	headers="$(curl -fsSI --max-time 15 \
		-H "Authorization: Bearer $token" \
		-H "Accept: application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.docker.distribution.manifest.v2+json" \
		"https://ghcr.io/v2/${REPO_PATH}/manifests/${TAG}" 2>>"$CMD_LOG")" || return 1
	digest="$(printf '%s\n' "$headers" | tr -d '\r' | sed -n 's/^[Dd]ocker-[Cc]ontent-[Dd]igest:[[:space:]]*//p' | head -1)"
	[[ "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || return 1
	printf '%s' "$digest"
}

# The digest this install is running now, from the pin in .env, or from the running container if nothing
# is pinned yet. "unknown" if neither works.
current_digest() {
	local pinned id
	pinned="$(env_get CINNABAR_IMAGE "")"
	if [[ "$pinned" == *@sha256:* ]]; then
		printf 'sha256:%s' "${pinned##*@sha256:}"
		return
	fi
	id="$(docker compose ps -q "$SERVICE" 2>/dev/null | head -1 || true)"
	if [ -n "$id" ]; then
		docker inspect --format '{{index .RepoDigests 0}}' "$(docker inspect --format '{{.Image}}' "$id")" 2>/dev/null |
			sed -n 's/.*@\(sha256:[0-9a-f]\{64\}\)$/\1/p' | head -1 | grep . || printf 'unknown'
		return
	fi
	printf 'unknown'
}

write_available() { # <current digest> <latest digest>
	local cur="$1" latest="$2" avail="true"
	[ "$cur" = "$latest" ] && avail="false"
	atomic_write "$AVAILABLE_FILE" "$(printf '{"current":"%s","latest":"%s","latest_digest":"%s","checked_at":"%s","update_available":%s}' \
		"$(short "$cur")" "$(short "$latest")" "$latest" "$(now)" "$avail")"
}

TARGET_IMAGE=""
write_result() { # <ok|failed|skipped> <detail>
	atomic_write "$RESULT_FILE" "$(printf '{"status":"%s","detail":"%s","target":"%s","finished_at":"%s"}' \
		"$(json_escape "$1")" "$(json_escape "$2")" "$(json_escape "$TARGET_IMAGE")" "$(now)")"
}

# Copy the logs aside before anything moves. Nothing writes them on the box yet (the viewer is
# read-only; the logs arrive from the laptop), but the step is here so the first night something does
# write them is not the night the rollback has nothing to restore. A copy failure stops the update with
# nothing changed.
snapshot_logs() {
	rm -rf "$SNAPSHOT_DIR"
	mkdir -p "$SNAPSHOT_DIR"
	local found=0 f
	for f in "$DATA_DIR"/*.jsonl; do
		[ -e "$f" ] || continue
		cp -p "$f" "$SNAPSHOT_DIR/"
		found=1
	done
	[ "$found" -eq 1 ] && echo "sitting logs copied to $SNAPSHOT_DIR"
	return 0
}

restore_logs() {
	[ -d "$SNAPSHOT_DIR" ] || return 0
	timeout 60 docker compose stop "$SERVICE" 2>&1 | tee "$CMD_LOG" || true
	local f
	for f in "$SNAPSHOT_DIR"/*.jsonl; do
		[ -e "$f" ] || continue
		cp -p "$f" "$DATA_DIR/"
	done
	echo "restored the sitting logs copied before this update"
}

# Poll the container's own health check. `up` returning only means the container was told to start; the
# image's HEALTHCHECK (cinnabar doctor --probe) is what says it is serving.
wait_healthy() {
	local id health="unknown"
	id="$(docker compose ps -q "$SERVICE" 2>/dev/null | head -1 || true)"
	for _ in $(seq 1 "$HEALTH_POLLS"); do
		health="$(docker inspect --format '{{.State.Health.Status}}' "$id" 2>/dev/null || echo unknown)"
		if [ "$health" = "healthy" ] || [ "$health" = "unhealthy" ]; then break; fi
		sleep "$HEALTH_SLEEP"
	done
	[ "$health" = "healthy" ]
}

# Put the previous image back, and the log copy with it. Non-zero if the rollback itself failed,
# which includes the previous image coming up but never becoming healthy.
rollback_container() {
	if [ -n "$PREVIOUS_IMAGE" ]; then set_pinned_image "$PREVIOUS_IMAGE"; fi
	restore_logs
	if timeout 60 docker compose up -d --force-recreate --no-deps "$SERVICE" 2>&1 | tee "$CMD_LOG"; then
		wait_healthy
		return
	fi
	return 1
}

report_failure() { # <detail>
	local detail="$1"
	write_result "failed" "$detail"
	echo "update failed: $detail" >&2
}

# ---------------------------------------------------------------------------
# start-up: one run at a time

exec 200>"$LOCK_FILE"
if ! flock -n 200; then
	echo "an update run is already in progress, skipping"
	exit 0
fi

TAG="$(env_get CINNABAR_UPDATE_TAG "$DEFAULT_TAG")"
if ! [[ "$TAG" =~ ^[A-Za-z0-9._-]{1,64}$ ]]; then
	write_result "failed" "CINNABAR_UPDATE_TAG in .env is not a valid tag name: $TAG"
	exit 1
fi

: >"$CMD_LOG"
if ! digest="$(resolve_latest_digest)"; then
	write_result "failed" "could not look up the newest version (tag $TAG) on GHCR: $(truncate_detail "$(cat "$CMD_LOG")")"
	exit 1
fi
TARGET_IMAGE="$REPO@$digest"
if ! valid_target "$TARGET_IMAGE"; then
	write_result "failed" "the image reference does not have the expected shape, refusing to use it: $TARGET_IMAGE"
	exit 1
fi

CURRENT="$(current_digest)"
if [ "$CURRENT" = "$digest" ]; then
	write_available "$CURRENT" "$digest"
	echo "already running the newest version ($(short "$digest"))"
	exit 0
fi
echo "updating cinnabar: $(short "$CURRENT") -> $(short "$digest")"

PREVIOUS_IMAGE="$(env_get CINNABAR_IMAGE "")"

if ! snapshot_logs; then
	write_result "failed" "could not copy the sitting logs before updating, so nothing was changed"
	exit 1
fi

if ! timeout 60 git -C "$INSTALL_DIR" pull --ff-only origin main 2>&1 | tee "$CMD_LOG"; then
	write_result "failed" "could not update the checkout: $(truncate_detail "$(cat "$CMD_LOG")")"
	exit 1
fi

set_pinned_image "$TARGET_IMAGE"
if ! timeout 300 docker compose pull "$SERVICE" 2>&1 | tee "$CMD_LOG"; then
	if [ -n "$PREVIOUS_IMAGE" ]; then set_pinned_image "$PREVIOUS_IMAGE"; fi
	write_result "failed" "docker compose pull failed: $(truncate_detail "$(cat "$CMD_LOG")")"
	exit 1
fi

if ! timeout 60 docker compose up -d --force-recreate --no-deps "$SERVICE" 2>&1 | tee "$CMD_LOG"; then
	detail="docker compose up failed: $(truncate_detail "$(cat "$CMD_LOG")")"
	if rollback_container; then
		report_failure "$detail"
	else
		report_failure "update failed AND rollback to the previous image also failed, Cinnabar may be down right now: $detail"
	fi
	exit 1
fi

if ! wait_healthy; then
	FAIL_LOG="$(timeout 20 docker compose logs --no-color --tail=30 "$SERVICE" 2>&1 || true)"
	detail="the new version started but never reported healthy: $(truncate_detail "$FAIL_LOG")"
	if rollback_container; then
		report_failure "$detail"
	else
		report_failure "update failed AND rollback to the previous image also failed, Cinnabar may be down right now: $detail"
	fi
	exit 1
fi

write_available "$digest" "$digest"
write_result "ok" "updated to $(short "$digest")"
echo "updated to $TARGET_IMAGE"
