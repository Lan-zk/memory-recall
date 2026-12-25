#!/usr/bin/env bash
# Install or remove a symlink to the bundled `mrecall` CLI on macOS.
#
# Usage:
#   ./install-cli.sh                # Links into /usr/local/bin (if writable) or ~/.local/bin
#   ./install-cli.sh --dir <path>   # Links into a custom directory
#   ./install-cli.sh --force        # Replace an existing symlink pointing elsewhere
#   ./install-cli.sh --uninstall    # Remove the symlink created in the target directory

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BUNDLED_BIN="${SCRIPT_DIR}/../MacOS/mrecall"
FALLBACK_BIN="/Applications/Memory Recall.app/Contents/MacOS/mrecall"

TARGET_DIR=""
FORCE=0
UNINSTALL=0

usage() {
    cat <<'EOF'
Usage: install-cli.sh [options]

Options:
  --dir <path>   Install symlink into <path>/mrecall
  --force        Replace an existing symlink (never overwrites regular files)
  --uninstall    Remove the mrecall symlink from the target directory
  -h, --help     Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --dir)
            if [[ $# -lt 2 ]]; then
                echo "Error: --dir requires a path argument" >&2
                exit 1
            fi
            TARGET_DIR="$2"
            shift 2
            ;;
        --force)
            FORCE=1
            shift
            ;;
        --uninstall)
            UNINSTALL=1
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

pick_default_dir() {
    if [[ -d "/usr/local/bin" && -w "/usr/local/bin" ]]; then
        printf '%s\n' "/usr/local/bin"
    elif [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
        printf '%s\n' "/usr/local/bin"
    else
        printf '%s\n' "${HOME}/.local/bin"
    fi
}

if [[ -z "$TARGET_DIR" ]]; then
    TARGET_DIR="$(pick_default_dir)"
fi

LINK_PATH="${TARGET_DIR}/mrecall"

if [[ "$UNINSTALL" -eq 1 ]]; then
    if [[ -L "$LINK_PATH" ]]; then
        rm "$LINK_PATH"
        echo "Removed symlink: ${LINK_PATH}"
    elif [[ -e "$LINK_PATH" ]]; then
        echo "Refusing to remove non-symlink file: ${LINK_PATH}" >&2
        exit 1
    else
        echo "Nothing to uninstall at ${LINK_PATH}"
    fi
    exit 0
fi

if [[ -x "$BUNDLED_BIN" ]]; then
    SOURCE_BIN="$(cd "$(dirname "$BUNDLED_BIN")" && pwd)/$(basename "$BUNDLED_BIN")"
elif [[ -x "$FALLBACK_BIN" ]]; then
    SOURCE_BIN="$FALLBACK_BIN"
else
    echo "Error: could not locate executable mrecall binary." >&2
    echo "Checked: ${BUNDLED_BIN}" >&2
    echo "Checked: ${FALLBACK_BIN}" >&2
    exit 1
fi

mkdir -p "$TARGET_DIR"

if [[ -e "$LINK_PATH" && ! -L "$LINK_PATH" ]]; then
    echo "Error: ${LINK_PATH} already exists and is not a symlink. Remove or move it first." >&2
    exit 1
fi

if [[ -L "$LINK_PATH" ]]; then
    EXISTING_TARGET="$(readlink "$LINK_PATH")"
    if [[ "$EXISTING_TARGET" == "$SOURCE_BIN" ]]; then
        echo "Already linked: ${LINK_PATH} -> ${SOURCE_BIN}"
    elif [[ "$FORCE" -eq 1 ]]; then
        ln -sfn "$SOURCE_BIN" "$LINK_PATH"
        echo "Updated symlink: ${LINK_PATH} -> ${SOURCE_BIN}"
    else
        echo "Error: ${LINK_PATH} already points to ${EXISTING_TARGET}. Re-run with --force to replace it." >&2
        exit 1
    fi
else
    ln -s "$SOURCE_BIN" "$LINK_PATH"
    echo "Installed symlink: ${LINK_PATH} -> ${SOURCE_BIN}"
fi

case ":${PATH}:" in
    *":${TARGET_DIR}:"*)
        echo "Ready: run 'mrecall --help' to verify."
        ;;
    *)
        echo ""
        echo "Note: ${TARGET_DIR} is not currently in your PATH."
        echo "Add this line to ~/.zshrc (or ~/.bash_profile) and reload your shell:"
        echo "  export PATH=\"${TARGET_DIR}:\$PATH\""
        ;;
esac
