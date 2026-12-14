#!/usr/bin/env bash
# Builds the web editor for eefsowa.xyz's /voicer/ and copies it into groove-agent-x (commit and deploy it there).
set -euo pipefail
cd "$(dirname "$0")/.."
gax="${GAX_DIR:-$HOME/dev/groove-agent-x}"
(cd app && trunk build --release --public-url /voicer/ --dist dist-gax)
mkdir -p "$gax/tools/static/voicer"
rsync -a --delete --exclude .trunk-lock app/dist-gax/ "$gax/tools/static/voicer/"
ls -la "$gax/tools/static/voicer"
