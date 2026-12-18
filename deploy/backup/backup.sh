#!/usr/bin/env bash
# Cinnabar's nightly backup: mirror the sitting logs in data/ to the project's own R2 bucket.
#
#   bash deploy/backup/backup.sh
#
# The logs are the artefact (K29, DEPLOY.md). The container does not write them yet — the viewer is
# read-only and the logs are produced on the laptop — so a box with an empty data/ records a receipt
# that says "skipped" and exits 0 rather than failing a nightly timer over a tree that does not exist.
#
# Copy, never sync: an empty or half-synced local data/ must never delete what is already in the
# bucket. `live` is the logs as files; `backups/` (local pre-update copies, receipts) is left out.
#
# The remote comes from CINNABAR_BACKUP_REMOTE in .env, defaulting to r2cinnabar:cinnabar-backups.
# The bucket and the scoped rclone remote are Autumn's to create (O9); until r2cinnabar exists this
# fails with a sentence saying so.
set -euo pipefail

DIR="${CINNABAR_INSTALL_DIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)}"
DATA="${CINNABAR_DATA_DIR:-$DIR/data}"
RECEIPTS="$DATA/backups/receipts.jsonl"

REMOTE="${CINNABAR_BACKUP_REMOTE:-}"
if [ -z "$REMOTE" ] && [ -f "$DIR/.env" ]; then
	REMOTE="$(sed -n 's/^CINNABAR_BACKUP_REMOTE=//p' "$DIR/.env" | tail -n 1)"
fi
REMOTE="${REMOTE:-r2cinnabar:cinnabar-backups}"
REMOTE="${REMOTE%/}"

cd "$DIR"
mkdir -p "$DATA/backups"

now() { date -u +%Y-%m-%dT%H:%M:%SZ; }

# One line per run, so a backup nobody watched still leaves evidence it ran and what it said.
receipt() { # <ok|failed|skipped> <detail>
	local detail
	detail="$(printf '%s' "$2" | sed 's/\\/\\\\/g; s/"/\\"/g' | tr '[:cntrl:]' ' ')"
	printf '{"at":"%s","target":"%s","status":"%s","detail":"%s"}\n' \
		"$(now)" "$REMOTE" "$1" "$detail" >>"$RECEIPTS"
}

finish() { # <ok|failed|skipped> <detail>
	receipt "$1" "$2"
	echo "backup $1: $2"
	[ "$1" = "failed" ] && exit 1
	exit 0
}

command -v rclone >/dev/null || finish "failed" "rclone is not installed on this host"

logs="$(find "$DATA" -maxdepth 1 -type f -name '*.jsonl' 2>/dev/null | wc -l | tr -d ' ')"
if [ "$logs" -eq 0 ]; then
	finish "skipped" "no sitting logs in $DATA yet; nothing to mirror"
fi

if ! rclone listremotes 2>/dev/null | grep -qx "${REMOTE%%:*}:"; then
	finish "failed" "rclone remote ${REMOTE%%:*} is not configured; the bucket and remote are Autumn's to create (O9, docs/DEPLOY.md)"
fi

if ! timeout 600 rclone copy --stats-one-line --exclude 'backups/**' "$DATA" "$REMOTE/live" 2>&1 | tee "$DATA/backups/.last-rclone.log" | tail -1; then
	finish "failed" "rclone copy to $REMOTE/live failed: $(tail -c 300 "$DATA/backups/.last-rclone.log" 2>/dev/null | tr '\n' ' ')"
fi

# Read back one object to prove the bucket has something, rather than trusting an exit code.
first="$(find "$DATA" -maxdepth 1 -type f -name '*.jsonl' | head -1 | xargs -n1 basename)"
size="$(timeout 60 rclone size "$REMOTE/live/$first" 2>/dev/null || true)"
if [ -z "$size" ]; then
	finish "failed" "the copy reported success but $REMOTE/live/$first could not be read back"
fi

finish "ok" "$logs log file(s) mirrored to $REMOTE/live ($first verified by read-back)"
