#!/bin/sh
# agent-harness (hkit) installer: build and install the hkit binary.
# Usage: curl -LsSf https://raw.githubusercontent.com/<owner>/agent-harness/main/install.sh | sh
# Or: git clone ... && cd agent-harness && ./install.sh

set -eu

HARNESS_HOME="${HARNESS_HOME:-$HOME/.harness}"
BIN="${HARNESS_BIN:-$HOME/.local/bin}"
REPO="${HARNESS_REPO:-https://github.com/EduardoShibukawa/agent-harness}"

onpath() { case ":$PATH:" in *":$1:"*) ;; *) false ;; esac; }
[ -n "${HARNESS_BIN:-}" ] || onpath "$BIN" || ! onpath /usr/local/bin || [ ! -w /usr/local/bin ] || BIN=/usr/local/bin

mkdir -p "$BIN" "$HARNESS_HOME"

SOURCE="$(cd "$(dirname "$0")" && pwd)"
if [ -f "$SOURCE/Cargo.toml" ]; then
    echo "Building from local source..."
    cd "$SOURCE"
    cargo build --release -p hkit-cli 2>&1 | tail -3
    cp "$SOURCE/target/release/hkit" "$BIN/hkit"
else
    echo "Cloning repository..."
    rm -rf "$HARNESS_HOME/src"
    git clone --depth 1 "$REPO" "$HARNESS_HOME/src"
    cd "$HARNESS_HOME/src"
    cargo build --release -p hkit-cli 2>&1 | tail -3
    cp "$HARNESS_HOME/src/target/release/hkit" "$BIN/hkit"
fi

chmod +x "$BIN/hkit"
echo "Installed hkit to $BIN/hkit"
echo "Run 'hkit doctor --repo .' to verify your environment."
EOF
chmod +x install.sh
echo "created"