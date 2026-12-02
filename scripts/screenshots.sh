#!/usr/bin/env bash
# Regenerates the landing page screenshots in src-web/public/images/ and the docs
# screenshots (scenes named docs-*) in src-docs/src/images/.
#   pnpm screenshots              # every scene
#   pnpm screenshots ai-panel     # one or more scenes by name
# Scenes live in src/lib/scenes.ts.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD

PORT=${SCREENSHOT_PORT:-1425}
OUT=src-web/public/images
DB_CONTAINER=selekt-demo-db
WORK=$(mktemp -d)
APP_PID=

# The dev binary of this checkout (other worktrees may run their own).
app_binary_pid() {
  for p in $(pgrep -f "target/debug/selekt"); do
    if [ "$(lsof -a -d cwd -p "$p" -Fn 2>/dev/null | tail -1)" = "n$ROOT/src-tauri" ]; then echo "$p"; fi
  done
}

cleanup() {
  # Stopping the binary makes `tauri dev` exit and stop vite.
  for p in $(app_binary_pid); do kill "$p"; done
  [ -n "$APP_PID" ] && kill "$APP_PID" 2>/dev/null
  rm -rf "$WORK"
}
trap cleanup EXIT

# screencapture needs Screen Recording for the app this runs in (Terminal, iTerm, Recur, ...).
swift - <<<'import CoreGraphics; exit(CGPreflightScreenCaptureAccess() ? 0 : 1)' || {
  echo "Missing Screen Recording permission. Enable it for the app running this script in"
  echo "System Settings → Privacy & Security → Screen & System Audio Recording, restart that app, and rerun."
  exit 1
}

# 1. Demo database on :5555, recreated whenever seed.sql changes.
SEED=src-web/public/seed.sql
SEED_HASH=$(shasum "$SEED" | cut -c1-12)
if [ "$(docker inspect -f '{{index .Config.Labels "seed"}}' "$DB_CONTAINER" 2>/dev/null)" != "$SEED_HASH" ]; then
  docker rm -f "$DB_CONTAINER" >/dev/null 2>&1 || true
  echo "Starting demo database..."
  docker run -d --name "$DB_CONTAINER" --label "seed=$SEED_HASH" -p 5555:5432 \
    -e POSTGRES_USER=demo -e POSTGRES_PASSWORD=demo -e POSTGRES_DB=selekt_demo \
    -v "$ROOT/$SEED:/docker-entrypoint-initdb.d/seed.sql:ro" \
    postgres:17-alpine >/dev/null
else
  docker start "$DB_CONTAINER" >/dev/null
fi
# Ready once the init script has run over TCP (the entrypoint seeds via a socket-only server first).
for i in $(seq 60); do
  docker exec "$DB_CONTAINER" psql -h 127.0.0.1 -U demo -d selekt_demo -tAc "SELECT 1 FROM orders LIMIT 1" >/dev/null 2>&1 && break
  [ "$i" = 60 ] && { echo "Demo database did not come up."; exit 1; }
  sleep 1
done

# 2. The app, against a throwaway app DB so real user data is never touched.
if [ -n "$(app_binary_pid)" ]; then
  echo "Selekt dev is already running from this checkout; quit it first."; exit 1
fi
echo "Starting Selekt (dev) on :$PORT..."
# SELEKT_SCREENSHOTS makes the app launch without activating (see src-tauri/src/lib.rs), so it
# never takes focus; the window then stays invisible except for the instant of each capture.
SELEKT_SCREENSHOTS=1 SELEKT_DB_PATH="$WORK/selekt.db" pnpm tauri dev --config \
  "{\"build\":{\"devUrl\":\"http://localhost:$PORT\",\"beforeDevCommand\":\"pnpm dev --port $PORT\"}}" \
  >"$WORK/app.log" 2>&1 &
APP_PID=$!
disown

# Ready once the webview has loaded scenes.ts and answers a ping.
for i in $(seq 300); do
  curl -sf -m 5 "http://localhost:$PORT/__scene?name=ping" >/dev/null 2>&1 && break
  if ! kill -0 "$APP_PID" 2>/dev/null || [ "$i" = 300 ]; then
    echo "App failed to start:"; tail -30 "$WORK/app.log"; exit 1
  fi
  sleep 1
done

scene_get() {
  local out; out=$(curl -s -w "\n%{http_code}" "http://localhost:$PORT/__scene?name=$1")
  [ "${out##*$'\n'}" = 200 ] || { echo "✗ $1: ${out%$'\n'*}"; exit 1; }
}
scene_get staged

# 3. Native window id of the app.
pid=$(app_binary_pid | head -1)
win=$(swift - "$pid" <<'SWIFT'
import CoreGraphics
let pid = Int(CommandLine.arguments[1])!
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
let width = { (w: [String: Any]) in (w[kCGWindowBounds as String] as? [String: Any])?["Width"] as? Int ?? 0 }
if let w = list.first(where: { $0[kCGWindowOwnerPID as String] as? Int == pid && width($0) > 600 }) {
  print(w[kCGWindowNumber as String]!)
}
SWIFT
)
[ -n "$win" ] || { echo "Could not find the Selekt window (pid $pid)."; exit 1; }

# 4. Scenes.
scenes=("$@")
[ ${#scenes[@]} -gt 0 ] || read -ra scenes <<<"$(curl -sf "http://localhost:$PORT/__scene?name=list")"

for scene in "${scenes[@]}"; do
  resp=$(curl -s -w '\n%{http_code}' "http://localhost:$PORT/__scene?name=$scene")
  body=${resp%$'\n'*}
  [ "${resp##*$'\n'}" = 200 ] || { echo "✗ $scene: $body"; exit 1; }
  # "<file>" or "<file> <x> <y> <w> <h>" (a crop, in window points)
  read -r file crop <<<"$body"
  case $file in */*) dest=$file ;; *) dest=$OUT/$file ;; esac
  # Opaque behind every other window just long enough to capture, then invisible again.
  scene_get revealed
  screencapture -x -o -l"$win" "$WORK/raw.png"
  scene_get staged
  # shellcheck disable=SC2086 # crop is four numbers
  swift scripts/frame-window.swift "$WORK/raw.png" "$dest" $crop
  echo "✓ $scene → $dest"
done
