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
BUNDLE_DIR="${DIST_DIR}/macos/${APP_NAME}"
ICON_PATH="${REPO_ROOT}/packaging/assets/AppIcon.icns"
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

usage() {
    cat <<'EOF'
Usage: build-macos.sh [options]

Options:
  --arch arm64|x86_64|universal  Target architecture (default: host architecture)
  --version <ver>                Override version (default: root Cargo.toml [workspace.package].version)
  --skip-build                   Skip cargo build and package existing release binaries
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

if [[ -z "$VERSION" ]]; then
    VERSION="$(read_workspace_version)"
fi
VERSION="${VERSION#v}"

for req in "$ICON_PATH" "$PLIST_TEMPLATE" "$INSTALL_CLI_SRC" "$SKILL_SRC"; do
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
cleanup() {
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
mkdir -p "$DMG_STAGE"
ditto "$BUNDLE_DIR" "${DMG_STAGE}/${APP_NAME}"
ln -s /Applications "${DMG_STAGE}/Applications"

cat > "${DMG_STAGE}/安装说明.txt" <<'EOF'
Memory Recall — macOS 安装说明 / Installation Guide
==================================================

1. 安装应用 / Install the App
   将「Memory Recall.app」拖入「Applications（应用程序）」文件夹。
   Drag "Memory Recall.app" into the "Applications" folder.

2. 首次打开提示（未公证的 Ad-hoc 签名版本）/ First-Launch Gatekeeper Notice
   如果 macOS 提示“无法验证开发者”或“已损坏，无法打开”，请在终端执行：
   If macOS blocks launch for an ad-hoc signed build, run in Terminal:

     xattr -cr "/Applications/Memory Recall.app"

   或者前往「系统设置 → 隐私与安全性」，点击「仍要打开」。
   Or open System Settings -> Privacy & Security and click "Open Anyway".

3. 可选：安装 mrecall 命令行与 MCP Server / Optional: Link the mrecall CLI
   运行内置脚本将 mrecall 软链接到 /usr/local/bin 或 ~/.local/bin：
   Run the bundled helper script to symlink mrecall into /usr/local/bin or ~/.local/bin:

     bash "/Applications/Memory Recall.app/Contents/Resources/install-cli.sh"

   接入 MCP 示例 / MCP quick start:
     mrecall mcp                         # 全量归档模式 / Full-archive mode
     mrecall --project /path/to/repo mcp # 项目作用域模式 / Project-scoped mode
EOF

DMG_NAME="Memory-Recall-${VERSION}-macos-${ARCH}.dmg"
DMG_PATH="${DIST_DIR}/${DMG_NAME}"
TAR_NAME="Memory-Recall-${VERSION}-macos-${ARCH}.tar.gz"
TAR_PATH="${DIST_DIR}/${TAR_NAME}"
SUMS_PATH="${DIST_DIR}/SHA256SUMS-macos-${ARCH}.txt"

echo "==> Creating DMG: ${DMG_PATH}"
mkdir -p "$DIST_DIR"
rm -f "$DMG_PATH" "$TAR_PATH"
hdiutil create \
    -volname "Memory Recall" \
    -srcfolder "$DMG_STAGE" \
    -ov \
    -format UDZO \
    -imagekey zlib-level=9 \
    "$DMG_PATH"

echo "==> Verifying DMG"
hdiutil verify "$DMG_PATH"

echo "==> Creating auto-update archive: ${TAR_PATH}"
COPYFILE_DISABLE=1 tar -C "${DIST_DIR}/macos" -czf "$TAR_PATH" "$APP_NAME"

(
    cd "$DIST_DIR"
    shasum -a 256 "$DMG_NAME" "$TAR_NAME" > "$(basename "$SUMS_PATH")"
)

echo "==> Done:"
echo "    App:      ${BUNDLE_DIR}"
echo "    DMG:      ${DMG_PATH}"
echo "    Tarball:  ${TAR_PATH}"
echo "    Checksum: ${SUMS_PATH}"
cat "$SUMS_PATH"
