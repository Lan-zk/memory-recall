#!/usr/bin/env bash
# Build and package Memory Recall for Linux x86_64 (.tar.gz + .deb + SHA256SUMS).
#
# Usage:
#   packaging/linux/build-linux.sh [--version <ver>] [--skip-build]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
DIST_DIR="${REPO_ROOT}/dist"
ICON_PNG="${REPO_ROOT}/packaging/assets/icon.png"
SKILL_SRC="${REPO_ROOT}/skills/memory-recall/SKILL.md"
README_SRC="${REPO_ROOT}/README.md"

VERSION=""
SKIP_BUILD=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --version)
            VERSION="${2:?--version requires a value}"
            shift 2
            ;;
        --skip-build)
            SKIP_BUILD=1
            shift
            ;;
        -h|--help)
            echo "Usage: build-linux.sh [--version <ver>] [--skip-build]"
            exit 0
            ;;
        *)
            echo "Error: unknown argument '$1'" >&2
            exit 1
            ;;
    esac
done

read_workspace_version() {
    python3 - "$REPO_ROOT/Cargo.toml" <<'PY'
import re, sys
from pathlib import Path
text = Path(sys.argv[1]).read_text(encoding="utf-8")
section = re.search(r'(?ms)^\[workspace\.package\]\s*(.*?)(?=^\[|\Z)', text)
if not section:
    sys.exit("Could not find [workspace.package] in Cargo.toml")
match = re.search(r'(?m)^version\s*=\s*"([^"]+)"', section.group(1))
if not match:
    sys.exit("Could not find version in [workspace.package]")
print(match.group(1))
PY
}

WORKSPACE_VERSION="$(read_workspace_version)"
if [[ -z "$VERSION" ]]; then
    VERSION="$WORKSPACE_VERSION"
fi
VERSION="${VERSION#v}"
if [[ "$VERSION" != "$WORKSPACE_VERSION" ]]; then
    echo "Error: --version '${VERSION}' does not match Cargo.toml [workspace.package].version '${WORKSPACE_VERSION}'. Compiled binaries embed the Cargo.toml version, so packaging a different version makes the in-app updater loop. Bump Cargo.toml first." >&2
    exit 1
fi

for req in "$ICON_PNG" "$SKILL_SRC"; do
    if [[ ! -f "$req" ]]; then
        echo "Error: missing required packaging input: ${req}" >&2
        exit 1
    fi
done

cd "$REPO_ROOT"
echo "==> Packaging Memory Recall v${VERSION} for Linux (x86_64)"

if [[ "$SKIP_BUILD" -eq 0 ]]; then
    cargo build --release --bin memory-recall-app --bin mrecall
fi

APP_BIN="${REPO_ROOT}/target/release/memory-recall-app"
CLI_BIN="${REPO_ROOT}/target/release/mrecall"
for bin in "$APP_BIN" "$CLI_BIN"; do
    if [[ ! -x "$bin" ]]; then
        echo "Error: expected executable not found: ${bin}" >&2
        exit 1
    fi
done

TEMP_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/memory-recall-linux-XXXXXX")"
cleanup() {
    rm -rf "$TEMP_STAGE"
}
trap cleanup EXIT

mkdir -p "$DIST_DIR"

# ---- 1. Portable .tar.gz ----
TAR_ROOT="${TEMP_STAGE}/Memory Recall"
mkdir -p "${TAR_ROOT}/skills/memory-recall"
cp "$APP_BIN" "${TAR_ROOT}/memory-recall-app"
cp "$CLI_BIN" "${TAR_ROOT}/mrecall"
chmod 755 "${TAR_ROOT}/memory-recall-app" "${TAR_ROOT}/mrecall"
cp "$SKILL_SRC" "${TAR_ROOT}/skills/memory-recall/SKILL.md"
cp "$ICON_PNG" "${TAR_ROOT}/memory-recall.png"
if [[ -f "$README_SRC" ]]; then
    cp "$README_SRC" "${TAR_ROOT}/README.md"
fi

cat > "${TAR_ROOT}/install.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
SRC_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${HOME}/.local"
mkdir -p "${PREFIX}/bin" "${PREFIX}/share/memory-recall/skills/memory-recall" "${PREFIX}/share/applications" "${PREFIX}/share/icons/hicolor/512x512/apps"
install -m 755 "${SRC_DIR}/memory-recall-app" "${PREFIX}/bin/memory-recall-app"
install -m 755 "${SRC_DIR}/mrecall" "${PREFIX}/bin/mrecall"
install -m 644 "${SRC_DIR}/skills/memory-recall/SKILL.md" "${PREFIX}/share/memory-recall/skills/memory-recall/SKILL.md"
install -m 644 "${SRC_DIR}/memory-recall.png" "${PREFIX}/share/icons/hicolor/512x512/apps/memory-recall.png"
cat > "${PREFIX}/share/applications/memory-recall.desktop" <<DESKTOP
[Desktop Entry]
Name=Memory Recall
Comment=Local-first cross-Agent memory cache and session handoff workbench
Exec=${PREFIX}/bin/memory-recall-app
Icon=memory-recall
Terminal=false
Type=Application
Categories=Development;Utility;
DESKTOP
echo "Installed Memory Recall to ${PREFIX}/bin (add ${PREFIX}/bin to PATH if needed)."
EOF
chmod 755 "${TAR_ROOT}/install.sh"

TAR_NAME="Memory-Recall-${VERSION}-linux-x86_64.tar.gz"
TAR_PATH="${DIST_DIR}/${TAR_NAME}"
rm -f "$TAR_PATH"
tar -C "$TEMP_STAGE" -czf "$TAR_PATH" "Memory Recall"

# ---- 2. Debian / Ubuntu .deb ----
DEB_ROOT="${TEMP_STAGE}/deb-pkg"
mkdir -p \
    "${DEB_ROOT}/DEBIAN" \
    "${DEB_ROOT}/usr/bin" \
    "${DEB_ROOT}/usr/share/memory-recall/skills/memory-recall" \
    "${DEB_ROOT}/usr/share/applications" \
    "${DEB_ROOT}/usr/share/icons/hicolor/512x512/apps"

install -m 755 "$APP_BIN" "${DEB_ROOT}/usr/bin/memory-recall-app"
install -m 755 "$CLI_BIN" "${DEB_ROOT}/usr/bin/mrecall"
install -m 644 "$SKILL_SRC" "${DEB_ROOT}/usr/share/memory-recall/skills/memory-recall/SKILL.md"
install -m 644 "$ICON_PNG" "${DEB_ROOT}/usr/share/icons/hicolor/512x512/apps/memory-recall.png"

cat > "${DEB_ROOT}/usr/share/applications/memory-recall.desktop" <<'EOF'
[Desktop Entry]
Name=Memory Recall
Comment=Local-first cross-Agent memory cache and session handoff workbench
Exec=/usr/bin/memory-recall-app
Icon=memory-recall
Terminal=false
Type=Application
Categories=Development;Utility;
EOF

cat > "${DEB_ROOT}/DEBIAN/control" <<EOF
Package: memory-recall
Version: ${VERSION}
Section: devel
Priority: optional
Architecture: amd64
Maintainer: Lan-zk <https://github.com/Lan-zk/memory-recall>
Depends: libc6, libgtk-3-0, libayatana-appindicator3-1 | libappindicator3-1, libxkbcommon0, libxkbcommon-x11-0, libfontconfig1
Description: Local-first cross-Agent memory cache and session handoff workbench
 Memory Recall unifies local coding-agent session archives, 3-tier memory
 caching (L0/L1/L2), MCP server, CLI, and native cross-Agent session handoff.
EOF

DEB_NAME="Memory-Recall-${VERSION}-linux-x86_64.deb"
DEB_PATH="${DIST_DIR}/${DEB_NAME}"
rm -f "$DEB_PATH"
dpkg-deb --build --root-owner-group "$DEB_ROOT" "$DEB_PATH"

SUMS_PATH="${DIST_DIR}/SHA256SUMS-linux-x86_64.txt"
(
    cd "$DIST_DIR"
    sha256sum "$TAR_NAME" "$DEB_NAME" > "$(basename "$SUMS_PATH")"
)

echo "==> Done:"
echo "    Tarball:  ${TAR_PATH}"
echo "    Debian:   ${DEB_PATH}"
echo "    Checksum: ${SUMS_PATH}"
cat "$SUMS_PATH"
