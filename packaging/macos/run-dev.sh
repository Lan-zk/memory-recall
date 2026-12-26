#!/usr/bin/env bash
# Assemble and launch an isolated local dev bundle ("Memory Recall Dev.app")
# inside a `.noindex` folder so macOS Spotlight, Launchpad, and Dock never
# collide with the installed `/Applications/Memory Recall.app`.
#
# Usage:
#   packaging/macos/run-dev.sh [--debug] [--skip-build] [--no-open] [-- <app-args>...]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
ICON_PATH="${REPO_ROOT}/packaging/assets/AppIcon.icns"
PLIST_TEMPLATE="${SCRIPT_DIR}/Info.plist.template"
INSTALL_CLI_SRC="${SCRIPT_DIR}/install-cli.sh"
SKILL_SRC="${REPO_ROOT}/skills/memory-recall/SKILL.md"

PROFILE="release"
SKIP_BUILD=0
DO_OPEN=1
APP_ARGS=()

while [[ $# -gt 0 ]]; do
    case "$1" in
        --debug)
            PROFILE="debug"
            shift
            ;;
        --skip-build)
            SKIP_BUILD=1
            shift
            ;;
        --no-open)
            DO_OPEN=0
            shift
            ;;
        --)
            shift
            APP_ARGS=("$@")
            break
            ;;
        -h|--help)
            cat <<'EOF'
Usage: run-dev.sh [--debug] [--skip-build] [--no-open] [-- <app-args>...]

Builds (unless --skip-build) and launches an isolated local dev app:
  Bundle:   target/dev-bundle.noindex/Memory Recall Dev.app
  BundleID: com.memoryrecall.app.dev
EOF
            exit 0
            ;;
        *)
            echo "Error: unknown argument '$1'" >&2
            exit 1
            ;;
    esac
done

DEV_ROOT="${REPO_ROOT}/target/dev-bundle.noindex"
DEV_APP="${DEV_ROOT}/Memory Recall Dev.app"

cd "$REPO_ROOT"

if [[ "$SKIP_BUILD" -eq 0 ]]; then
    if [[ "$PROFILE" == "release" ]]; then
        cargo build --release -p memory-gui -p memory-cli
    else
        cargo build -p memory-gui -p memory-cli
    fi
fi

BIN_DIR="${REPO_ROOT}/target/${PROFILE}"
APP_BIN="${BIN_DIR}/memory-recall-app"
CLI_BIN="${BIN_DIR}/mrecall"
for bin_path in "$APP_BIN" "$CLI_BIN"; do
    if [[ ! -x "$bin_path" ]]; then
        echo "Error: expected executable not found: ${bin_path}" >&2
        exit 1
    fi
done

VERSION="$(python3 - "$REPO_ROOT/Cargo.toml" <<'PY'
import re, sys
from pathlib import Path
text = Path(sys.argv[1]).read_text(encoding="utf-8")
sec = re.search(r'(?ms)^\[workspace\.package\]\s*(.*?)(?=^\[|\Z)', text)
m = re.search(r'(?m)^version\s*=\s*"([^"]+)"', sec.group(1))
print(m.group(1))
PY
)"

mkdir -p "$DEV_ROOT"
rm -rf "$DEV_APP"
mkdir -p \
    "${DEV_APP}/Contents/MacOS" \
    "${DEV_APP}/Contents/Resources/skills/memory-recall"

cp "$APP_BIN" "${DEV_APP}/Contents/MacOS/memory-recall-app"
cp "$CLI_BIN" "${DEV_APP}/Contents/MacOS/mrecall"
chmod 755 "${DEV_APP}/Contents/MacOS/memory-recall-app" "${DEV_APP}/Contents/MacOS/mrecall"
cp "$ICON_PATH" "${DEV_APP}/Contents/Resources/AppIcon.icns"
cp "$SKILL_SRC" "${DEV_APP}/Contents/Resources/skills/memory-recall/SKILL.md"
cp "$INSTALL_CLI_SRC" "${DEV_APP}/Contents/Resources/install-cli.sh"
chmod 755 "${DEV_APP}/Contents/Resources/install-cli.sh"

python3 - "$PLIST_TEMPLATE" "${DEV_APP}/Contents/Info.plist" "$VERSION" <<'PY'
import plistlib, sys
from pathlib import Path
from xml.sax.saxutils import escape

src, dst, ver = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
raw = src.read_text(encoding="utf-8").replace("__VERSION__", escape(ver))
data = plistlib.loads(raw.encode("utf-8"))
data["CFBundleName"] = "Memory Recall Dev"
data["CFBundleDisplayName"] = "Memory Recall Dev"
data["CFBundleIdentifier"] = "com.memoryrecall.app.dev"
dst.write_bytes(plistlib.dumps(data))
PY

plutil -lint "${DEV_APP}/Contents/Info.plist"
codesign --force --deep --sign - "$DEV_APP"
codesign --verify --deep --strict "$DEV_APP"
echo "==> Ready: ${DEV_APP} (com.memoryrecall.app.dev)"

if [[ "$DO_OPEN" -eq 1 ]]; then
    if [[ ${#APP_ARGS[@]} -gt 0 ]]; then
        open -n "$DEV_APP" --args "${APP_ARGS[@]}"
    else
        open "$DEV_APP"
    fi
fi
