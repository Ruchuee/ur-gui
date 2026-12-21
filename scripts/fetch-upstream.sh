#!/usr/bin/env bash
# Fetches the pinned Dear ImGui source that ur-gui is ported from into reference/imgui.
# The checkout is a read-only reference for porting work; it is gitignored and never built.
# To move the pin, change TAG and COMMIT together and note it in docs/porting.md.
set -euo pipefail

TAG="v1.93.1-docking"
COMMIT="144727fad6ded3055d388dadc4072c9c25ee1891"
DEST="$(cd "$(dirname "$0")/.." && pwd)/reference/imgui"

if [ -d "$DEST/.git" ]; then
    git -C "$DEST" fetch --quiet --depth 1 origin "refs/tags/$TAG:refs/tags/$TAG"
    git -C "$DEST" checkout --quiet "$TAG"
else
    mkdir -p "$(dirname "$DEST")"
    git clone --quiet --depth 1 --branch "$TAG" https://github.com/ocornut/imgui.git "$DEST"
fi

actual="$(git -C "$DEST" rev-parse HEAD)"
if [ "$actual" != "$COMMIT" ]; then
    echo "error: $TAG resolved to $actual, expected $COMMIT" >&2
    exit 1
fi
echo "reference/imgui is at $TAG ($COMMIT)"
