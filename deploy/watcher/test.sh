#!/usr/bin/env bash
# Offline tests for the update watcher and the backup script, run by `make check`.
#
# No network, no Docker and no potato: `curl`, `docker`, `git`, `rclone` and `timeout` are shims on PATH
# in a scratch install tree, so the real scripts run end to end against a recorded world. The five cases:
#
#   1. already newest   — nothing pulled, no result written, available says no update
#   2. update ok        — pin moves, container recreated, result ok, the log was copied before it moved
#   3. rollback         — the new image never goes healthy: the old pin and the log copy go back
#   4. bad tag          — a tag that is not a valid name is refused before anything is asked
#   5. registry down    — a failed digest lookup is a failed result, not a silent exit
#
# And for the backup: an empty data/ is `skipped` with exit 0, and a log with no rclone remote configured
# is `failed` saying so.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "$HERE/../.." && pwd)"
UPDATE="$REPO_DIR/deploy/watcher/update.sh"
BACKUP="$REPO_DIR/deploy/backup/backup.sh"

OLD_DIGEST="sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
NEW_DIGEST="sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
OLD_REF="ghcr.io/autumnsgrove/cinnabar@$OLD_DIGEST"
NEW_REF="ghcr.io/autumnsgrove/cinnabar@$NEW_DIGEST"

FAILED=0
pass() { printf '  ok    %s\n' "$1"; }
fail() {
	printf '  FAIL  %s\n' "$1"
	FAILED=1
}

# make_world <name> creates a scratch install tree and a shim bin dir, and prints nothing.
make_world() {
	WORLD="$(mktemp -d)"
	BIN="$WORLD/bin"
	mkdir -p "$BIN" "$WORLD/install/data" "$WORLD/install/update-signal"
	cat >"$WORLD/install/.env" <<EOF
CINNABAR_IMAGE=$OLD_REF
CINNABAR_UID=1000
CINNABAR_GID=1000
CINNABAR_ALLOW_HOST=example.ts.net
EOF
	echo '{"type":"sitting.start"}' >"$WORLD/install/data/s-test-01.jsonl"

	cat >"$BIN/curl" <<'SHIM'
#!/usr/bin/env bash
# curl shim: token or manifest header. FAKE_CURL_DOWN makes every call fail.
if [ "${FAKE_CURL_DOWN:-no}" = "yes" ]; then exit 22; fi
case "$*" in
*ghcr.io/token*) printf '{"token":"t"}' ;;
*manifests/*) printf 'HTTP/2 200\r\ndocker-content-digest: %s\r\n' "${FAKE_DIGEST:?}" ;;
*) exit 22 ;;
esac
SHIM

	cat >"$BIN/docker" <<'SHIM'
#!/usr/bin/env bash
# docker shim: records every call; health is healthy only when the .env pins the digest the world is happy with.
echo "$*" >>"${FAKE_DOCKER_LOG:?}"
case "$*" in
compose\ ps\ -q*) echo cid ;;
compose\ pull* | compose\ stop* | compose\ up*) exit 0 ;;
compose\ logs*) echo "cinnabar: failed to start" ;;
inspect\ --format\ \{\{.State.Health.Status\}\}*)
	pinned="$(sed -n 's/^CINNABAR_IMAGE=.*@\(sha256:.*\)$/\1/p' "${FAKE_ENV:?}")"
	if [ "$pinned" = "${FAKE_GOOD_DIGEST:?}" ]; then echo healthy; else echo unhealthy; fi
	;;
inspect*) echo "[unused]" ;;
*) exit 0 ;;
esac
SHIM

	cat >"$BIN/git" <<'SHIM'
#!/usr/bin/env bash
exit 0
SHIM

	cat >"$BIN/timeout" <<'SHIM'
#!/usr/bin/env bash
shift
exec "$@"
SHIM

	cat >"$BIN/rclone" <<'SHIM'
#!/usr/bin/env bash
case "$1" in
listremotes) cat "${FAKE_RCLONE_REMOTES:-/dev/null}" ;;
version) echo "rclone v0.0.0" ;;
*) exit 0 ;;
esac
SHIM

	chmod +x "$BIN/curl" "$BIN/docker" "$BIN/git" "$BIN/timeout" "$BIN/rclone"
}

run_update() {
	PATH="$BIN:$PATH" \
		CINNABAR_INSTALL_DIR="$WORLD/install" \
		CINNABAR_HEALTH_POLLS=2 CINNABAR_HEALTH_SLEEP=0 \
		FAKE_DIGEST="$NEW_DIGEST" \
		FAKE_ENV="$WORLD/install/.env" \
		FAKE_DOCKER_LOG="$WORLD/docker.log" \
		FAKE_GOOD_DIGEST="${FAKE_GOOD_DIGEST:-$NEW_DIGEST}" \
		FAKE_CURL_DOWN="${FAKE_CURL_DOWN:-no}" \
		"$UPDATE" >"$WORLD/out.log" 2>&1
}

env_pin() { sed -n 's/^CINNABAR_IMAGE=//p' "$WORLD/install/.env"; }

echo "watcher:"

# 1. already newest
make_world
sed -i.bak "s|^CINNABAR_IMAGE=.*|CINNABAR_IMAGE=$NEW_REF|" "$WORLD/install/.env"
if run_update && [ "$(env_pin)" = "$NEW_REF" ] && [ ! -f "$WORLD/install/update-signal/result" ] &&
	grep -q '"update_available":false' "$WORLD/install/update-signal/available"; then
	pass "already newest: nothing moved, no result written"
else
	fail "already newest ($(cat "$WORLD/out.log"))"
fi

# 2. update ok
make_world
if run_update && [ "$(env_pin)" = "$NEW_REF" ] &&
	grep -q '"status":"ok"' "$WORLD/install/update-signal/result" &&
	grep -q '"latest":"bbbbbbbbbbbb"' "$WORLD/install/update-signal/available" &&
	[ -f "$WORLD/install/data/backups/pre-update/s-test-01.jsonl" ] &&
	grep -q "pull cinnabar" "$WORLD/docker.log" && grep -q "up -d --force-recreate" "$WORLD/docker.log"; then
	pass "update ok: pin moved, container recreated, log copied first"
else
	fail "update ok ($(cat "$WORLD/out.log"))"
fi

# 3. rollback: the old image is the healthy one, so the new one failing rolls back and succeeds
make_world
if FAKE_GOOD_DIGEST="$OLD_DIGEST" run_update; then
	fail "rollback: the run should exit non-zero"
elif [ "$(env_pin)" = "$OLD_REF" ] &&
	grep -q '"status":"failed"' "$WORLD/install/update-signal/result" &&
	grep -q "never reported healthy" "$WORLD/install/update-signal/result" &&
	[ "$(grep -c "up -d --force-recreate" "$WORLD/docker.log")" -eq 2 ]; then
	pass "rollback: new image unhealthy, pin restored and container recreated from the old digest"
else
	fail "rollback (pin=$(env_pin); $(cat "$WORLD/out.log"))"
fi

# 4. bad tag
make_world
printf 'CINNABAR_UPDATE_TAG=not a tag\n' >>"$WORLD/install/.env"
if run_update; then
	fail "bad tag should be refused"
elif grep -q '"status":"failed"' "$WORLD/install/update-signal/result" && grep -q "not a valid tag" "$WORLD/install/update-signal/result" &&
	[ ! -f "$WORLD/docker.log" ]; then
	pass "bad tag: refused before anything was asked"
else
	fail "bad tag ($(cat "$WORLD/out.log"))"
fi

# 5. registry down
make_world
if FAKE_CURL_DOWN=yes run_update; then
	fail "registry down should fail"
elif grep -q '"status":"failed"' "$WORLD/install/update-signal/result" && grep -q "could not look up" "$WORLD/install/update-signal/result"; then
	pass "registry down: failed result, not a silent exit"
else
	fail "registry down ($(cat "$WORLD/out.log"))"
fi

echo "backup:"

run_backup() {
	PATH="$BIN:$PATH" CINNABAR_INSTALL_DIR="$WORLD/install" FAKE_RCLONE_REMOTES="${FAKE_RCLONE_REMOTES:-/dev/null}" \
		"$BACKUP" >"$WORLD/backup.log" 2>&1
}

# 6. empty data/ is skipped, exit 0
make_world
rm -f "$WORLD/install/data/s-test-01.jsonl"
if run_backup && grep -q '"status":"skipped"' "$WORLD/install/data/backups/receipts.jsonl"; then
	pass "empty data/: skipped with a receipt, exit 0"
else
	fail "empty data/ ($(cat "$WORLD/backup.log"))"
fi

# 7. a log with no remote configured fails saying so
make_world
if run_backup; then
	fail "no rclone remote should fail"
elif grep -q '"status":"failed"' "$WORLD/install/data/backups/receipts.jsonl" && grep -q "not configured" "$WORLD/install/data/backups/receipts.jsonl"; then
	pass "no remote: failed receipt naming the missing remote"
else
	fail "no remote ($(cat "$WORLD/backup.log"))"
fi

rm -rf "$WORLD"
if [ "$FAILED" -ne 0 ]; then
	echo "deploy tests: FAILED"
	exit 1
fi
echo "deploy tests: all passed"
