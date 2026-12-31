#!/usr/bin/env bash
# Build, sign, bundle, and package Memory Recall for macOS (.app + .dmg).
#
# Usage:
#   packaging/macos/build-macos.sh [--arch arm64|x86_64|universal] [--version <ver>] [--skip-build]
#
# Environment:
#   APPLE_SIGNING_IDENTITY  Optional Developer ID Application identity.
#                           If unset, ad-hoc signs with `codesign --force --deep --sign -`.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
DIST_DIR="${REPO_ROOT}/dist"
APP_NAME="Memory Recall.app"
ICON_PATH="${REPO_ROOT}/packaging/assets/AppIcon.icns"
DMG_BG_SRC="${REPO_ROOT}/packaging/assets/dmg-background.tiff"
PLIST_TEMPLATE="${SCRIPT_DIR}/Info.plist.template"
INSTALL_CLI_SRC="${SCRIPT_DIR}/install-cli.sh"
SKILL_SRC="${REPO_ROOT}/skills/memory-recall/SKILL.md"

HOST_ARCH_RAW="$(uname -m)"
case "$HOST_ARCH_RAW" in
    arm64|aarch64) HOST_ARCH="arm64" ;;
    x86_64) HOST_ARCH="x86_64" ;;
    *)
        echo "Error: unsupported host architecture '${HOST_ARCH_RAW}'" >&2
        exit 1
        ;;
esac

ARCH="$HOST_ARCH"
VERSION=""
SKIP_BUILD=0
KEEP_APP=0

usage() {
    cat <<'EOF'
Usage: build-macos.sh [options]

Options:
  --arch arm64|x86_64|universal  Target architecture (default: host architecture)
  --version <ver>                Override version (default: root Cargo.toml [workspace.package].version)
  --skip-build                   Skip cargo build and package existing release binaries
  --keep-app                     Also copy the unpacked .app into dist/macos/ (off by default to avoid Spotlight duplicates)
  -h, --help                     Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --arch)
            if [[ $# -lt 2 ]]; then
                echo "Error: --arch requires a value" >&2
                exit 1
            fi
            ARCH="$2"
            shift 2
            ;;
        --version)
            if [[ $# -lt 2 ]]; then
                echo "Error: --version requires a value" >&2
                exit 1
            fi
            VERSION="$2"
            shift 2
            ;;
        --skip-build)
            SKIP_BUILD=1
            shift
            ;;
        --keep-app)
            KEEP_APP=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Error: unknown argument '$1'" >&2
            usage >&2
            exit 1
            ;;
    esac
done

case "$ARCH" in
    arm64|x86_64|universal) ;;
    *)
        echo "Error: invalid --arch '${ARCH}' (expected arm64, x86_64, or universal)" >&2
        exit 1
        ;;
esac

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

for req in "$ICON_PATH" "$DMG_BG_SRC" "$PLIST_TEMPLATE" "$INSTALL_CLI_SRC" "$SKILL_SRC"; do
    if [[ ! -f "$req" ]]; then
        echo "Error: missing required packaging input: ${req}" >&2
        exit 1
    fi
done

target_triple_for_arch() {
    case "$1" in
        arm64) printf '%s\n' "aarch64-apple-darwin" ;;
        x86_64) printf '%s\n' "x86_64-apple-darwin" ;;
    esac
}

echo "==> Packaging Memory Recall v${VERSION} for macOS (${ARCH})"

APP_BIN_SRC=""
CLI_BIN_SRC=""
TEMP_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/memory-recall-macos-XXXXXX")"
BUNDLE_DIR="${TEMP_STAGE}/${APP_NAME}"
DMG_DEV=""
cleanup() {
    if [[ -n "$DMG_DEV" ]]; then
        hdiutil detach "$DMG_DEV" >/dev/null 2>&1 || hdiutil detach -force "$DMG_DEV" >/dev/null 2>&1 || true
        DMG_DEV=""
    fi
    rm -rf "$TEMP_STAGE"
}
trap cleanup EXIT

cd "$REPO_ROOT"

if [[ "$ARCH" == "universal" ]]; then
    ARM_TARGET="aarch64-apple-darwin"
    X64_TARGET="x86_64-apple-darwin"
    if [[ "$SKIP_BUILD" -eq 0 ]]; then
        echo "==> Building release binaries for ${ARM_TARGET}"
        cargo build --release --target "$ARM_TARGET" --bin memory-recall-app --bin mrecall
        echo "==> Building release binaries for ${X64_TARGET}"
        cargo build --release --target "$X64_TARGET" --bin memory-recall-app --bin mrecall
    fi
    for bin_name in memory-recall-app mrecall; do
        arm_bin="${REPO_ROOT}/target/${ARM_TARGET}/release/${bin_name}"
        x64_bin="${REPO_ROOT}/target/${X64_TARGET}/release/${bin_name}"
        if [[ ! -x "$arm_bin" || ! -x "$x64_bin" ]]; then
            echo "Error: missing binary for universal merge: ${arm_bin} or ${x64_bin}" >&2
            exit 1
        fi
        lipo -create "$arm_bin" "$x64_bin" -output "${TEMP_STAGE}/${bin_name}"
    done
    APP_BIN_SRC="${TEMP_STAGE}/memory-recall-app"
    CLI_BIN_SRC="${TEMP_STAGE}/mrecall"
else
    if [[ "$ARCH" == "$HOST_ARCH" ]]; then
        if [[ "$SKIP_BUILD" -eq 0 ]]; then
            echo "==> Building release binaries for host (${ARCH})"
            cargo build --release --bin memory-recall-app --bin mrecall
        fi
        BIN_DIR="${REPO_ROOT}/target/release"
    else
        TARGET_TRIPLE="$(target_triple_for_arch "$ARCH")"
        if [[ "$SKIP_BUILD" -eq 0 ]]; then
            echo "==> Building release binaries for ${TARGET_TRIPLE}"
            cargo build --release --target "$TARGET_TRIPLE" --bin memory-recall-app --bin mrecall
        fi
        BIN_DIR="${REPO_ROOT}/target/${TARGET_TRIPLE}/release"
    fi
    APP_BIN_SRC="${BIN_DIR}/memory-recall-app"
    CLI_BIN_SRC="${BIN_DIR}/mrecall"
fi

for bin_path in "$APP_BIN_SRC" "$CLI_BIN_SRC"; do
    if [[ ! -x "$bin_path" ]]; then
        echo "Error: expected executable binary not found: ${bin_path}" >&2
        exit 1
    fi
done

echo "==> Assembling ${BUNDLE_DIR}"
rm -rf "$BUNDLE_DIR"
mkdir -p \
    "${BUNDLE_DIR}/Contents/MacOS" \
    "${BUNDLE_DIR}/Contents/Resources/skills/memory-recall"

cp "$APP_BIN_SRC" "${BUNDLE_DIR}/Contents/MacOS/memory-recall-app"
cp "$CLI_BIN_SRC" "${BUNDLE_DIR}/Contents/MacOS/mrecall"
chmod 755 "${BUNDLE_DIR}/Contents/MacOS/memory-recall-app" "${BUNDLE_DIR}/Contents/MacOS/mrecall"

cp "$ICON_PATH" "${BUNDLE_DIR}/Contents/Resources/AppIcon.icns"
cp "$SKILL_SRC" "${BUNDLE_DIR}/Contents/Resources/skills/memory-recall/SKILL.md"
cp "$INSTALL_CLI_SRC" "${BUNDLE_DIR}/Contents/Resources/install-cli.sh"
chmod 755 "${BUNDLE_DIR}/Contents/Resources/install-cli.sh"

# Render Info.plist safely without sed delimiter issues.
python3 - "$PLIST_TEMPLATE" "${BUNDLE_DIR}/Contents/Info.plist" "$VERSION" <<'PY'
import sys
from pathlib import Path
from xml.sax.saxutils import escape

src, dst, ver = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
dst.write_text(src.read_text(encoding="utf-8").replace("__VERSION__", escape(ver)), encoding="utf-8")
PY

plutil -lint "${BUNDLE_DIR}/Contents/Info.plist"

if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
    echo "==> Code-signing with identity: ${APPLE_SIGNING_IDENTITY}"
    codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" \
        "${BUNDLE_DIR}/Contents/MacOS/mrecall"
    codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" \
        "${BUNDLE_DIR}/Contents/MacOS/memory-recall-app"
    codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" \
        "$BUNDLE_DIR"
else
    echo "==> Ad-hoc code-signing bundle"
    codesign --force --deep --sign - "$BUNDLE_DIR"
fi

echo "==> Verifying code signature"
codesign --verify --deep --strict --verbose=2 "$BUNDLE_DIR"

DMG_STAGE="${TEMP_STAGE}/dmg-stage"
mkdir -p "${DMG_STAGE}/.background"
ditto "$BUNDLE_DIR" "${DMG_STAGE}/${APP_NAME}"
ln -s /Applications "${DMG_STAGE}/Applications"
cp "$DMG_BG_SRC" "${DMG_STAGE}/.background/background.tiff"
cp "$ICON_PATH" "${DMG_STAGE}/.VolumeIcon.icns"

DMG_NAME="Memory-Recall-${VERSION}-macos-${ARCH}.dmg"
DMG_PATH="${DIST_DIR}/${DMG_NAME}"
TAR_NAME="Memory-Recall-${VERSION}-macos-${ARCH}.tar.gz"
TAR_PATH="${DIST_DIR}/${TAR_NAME}"
SUMS_PATH="${DIST_DIR}/SHA256SUMS-macos-${ARCH}.txt"
RW_DMG="${TEMP_STAGE}/rw-temp.dmg"

echo "==> Creating styled DMG: ${DMG_PATH}"
mkdir -p "$DIST_DIR"
rm -f "$DMG_PATH" "$TAR_PATH" "$RW_DMG"

STAGE_VOLNAME="Memory Recall Staging $$"

# Phase 1: create HFS+ read-write image with a unique volume name and headroom
# so Finder never collides with an already-mounted "Memory Recall" volume.
hdiutil create \
    -volname "$STAGE_VOLNAME" \
    -srcfolder "$DMG_STAGE" \
    -fs HFS+ \
    -fsargs "-c c=64,a=16,e=16" \
    -format UDRW \
    -ov \
    "$RW_DMG"

STAGE_KB="$(du -sk "$DMG_STAGE" | awk '{print $1}')"
TARGET_MB=$(( (STAGE_KB / 1024) + 32 ))
hdiutil resize -size "${TARGET_MB}m" "$RW_DMG"

# Phase 2: attach without auto-open and parse exact dev-entry + mount-point from plist
ATTACH_PLIST="${TEMP_STAGE}/attach.plist"
hdiutil attach -readwrite -noverify -noautoopen -plist "$RW_DMG" > "$ATTACH_PLIST"
read -r DMG_DEV MOUNT_POINT < <(python3 - "$ATTACH_PLIST" <<'PY'
import plistlib, sys
data = plistlib.loads(open(sys.argv[1], "rb").read())
dev = ""
mnt = ""
for ent in data.get("system-entities", []):
    if ent.get("mount-point"):
        dev = ent.get("dev-entry", "")
        mnt = ent["mount-point"]
        break
if not dev or not mnt:
    sys.exit("Failed to parse dev-entry/mount-point from hdiutil attach plist")
print(f"{dev}\t{mnt}")
PY
)
echo "==> Mounted read-write DMG at ${MOUNT_POINT} (${DMG_DEV})"

# Copy custom volume icon after mounting (hdiutil create -srcfolder can drop .VolumeIcon.icns)
cp -f "$ICON_PATH" "${MOUNT_POINT}/.VolumeIcon.icns"

# Mark custom volume icon and hide background assets
if command -v SetFile >/dev/null 2>&1; then
    SetFile -a C "$MOUNT_POINT" || true
    SetFile -a V "${MOUNT_POINT}/.background" "${MOUNT_POINT}/.VolumeIcon.icns" || true
else
    chflags hidden "${MOUNT_POINT}/.background" "${MOUNT_POINT}/.VolumeIcon.icns" || true
fi

# Apply Finder window layout (660x420 logical artwork + titlebar chrome)
apply_finder_layout() {
    osascript - "$MOUNT_POINT" "${MOUNT_POINT}/.background/background.tiff" "$APP_NAME" <<'OSA'
on run argv
    set mountPath to item 1 of argv
    set bgPath to item 2 of argv
    set appName to item 3 of argv
    set targetFolder to (POSIX file mountPath) as alias
    set bgFile to (POSIX file bgPath) as alias

    tell application "Finder"
        open targetFolder
        set win to container window of targetFolder
        repeat 10 times
            if exists win then exit repeat
            delay 0.3
        end repeat
        set current view of win to icon view
        set toolbar visible of win to false
        set statusbar visible of win to false
        set the bounds of win to {180, 160, 840, 608}
        set viewOptions to the icon view options of win
        set arrangement of viewOptions to not arranged
        set icon size of viewOptions to 104
        set text size of viewOptions to 13
        set background picture of viewOptions to bgFile
        set position of item appName of win to {185, 176}
        set position of item "Applications" of win to {475, 176}
        close win
        delay 0.4
        open targetFolder
        update targetFolder without registering applications
        delay 1.2
        close container window of targetFolder
    end tell
end run
OSA
}

LAYOUT_OK=0
if command -v osascript >/dev/null 2>&1; then
    for attempt in 1 2 3; do
        if apply_finder_layout; then
            LAYOUT_OK=1
            echo "==> Applied Finder DMG layout (attempt ${attempt})"
            break
        fi
        echo "::warning::Finder DMG layout attempt ${attempt} failed; retrying..." >&2
        sleep 1
    done
    if [[ "$LAYOUT_OK" -eq 0 ]]; then
        echo "::warning::Could not apply Finder DMG layout on this host; shipping unstyled DMG." >&2
    fi
else
    echo "::warning::osascript not available; shipping unstyled DMG." >&2
fi

# Rename staging volume back to the final display name before finalizing
diskutil rename "$DMG_DEV" "Memory Recall" >/dev/null
sync
chmod -Rf go-w "/Volumes/Memory Recall" 2>/dev/null || chmod -Rf go-w "$MOUNT_POINT" 2>/dev/null || true
hdiutil detach "$DMG_DEV"
DMG_DEV=""

# Phase 3: convert to compressed read-only UDZO image
hdiutil convert "$RW_DMG" \
    -format UDZO \
    -imagekey zlib-level=9 \
    -ov \
    -o "$DMG_PATH"

echo "==> Verifying DMG"
hdiutil verify "$DMG_PATH"

echo "==> Creating auto-update archive: ${TAR_PATH}"
COPYFILE_DISABLE=1 tar -C "${TEMP_STAGE}" -czf "$TAR_PATH" "$APP_NAME"

if [[ "$KEEP_APP" -eq 1 ]]; then
    mkdir -p "${DIST_DIR}/macos"
    rm -rf "${DIST_DIR}/macos/${APP_NAME}"
    ditto "$BUNDLE_DIR" "${DIST_DIR}/macos/${APP_NAME}"
fi

(
    cd "$DIST_DIR"
    shasum -a 256 "$DMG_NAME" "$TAR_NAME" > "$(basename "$SUMS_PATH")"
)

echo "==> Done:"
if [[ "$KEEP_APP" -eq 1 ]]; then
    echo "    App:      ${DIST_DIR}/macos/${APP_NAME}"
fi
echo "    DMG:      ${DMG_PATH}"
echo "    Tarball:  ${TAR_PATH}"
echo "    Checksum: ${SUMS_PATH}"
cat "$SUMS_PATH"
