#!/usr/bin/env bash
# Dual-track local dev/test helper for Memory Recall on macOS / Linux.
#
# Usage:
#   ./scripts/dev-run.sh sandbox [--clone-prod] [--skip-build] [--debug] [--dev-home PATH]
#   ./scripts/dev-run.sh route   [--clone-prod] [--sync-skills] [--skip-build] [--debug] [--dev-home PATH]
#   ./scripts/dev-run.sh status
#   ./scripts/dev-run.sh restore

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
PROD_HOME="${HOME}/.memory-recall"
DEFAULT_DEV_HOME="${HOME}/.memory-recall-dev"
STABLE_BIN_DIR="${PROD_HOME}/bin"
SKILL_BACKUP_DIR="${PROD_HOME}/backups/dev-skill-sync"
SKILL_MANIFEST="${PROD_HOME}/.dev-skill-backups.tsv"
REPO_SKILL="${REPO_ROOT}/skills/memory-recall/SKILL.md"

MODE="${1:-sandbox}"
if [[ $# -gt 0 ]]; then
  shift
fi

CLONE_PROD=0
SYNC_SKILLS=0
SKIP_BUILD=0
DEBUG_BUILD=0
DEV_HOME="${DEFAULT_DEV_HOME}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --clone-prod) CLONE_PROD=1 ;;
    --sync-skills) SYNC_SKILLS=1 ;;
    --skip-build) SKIP_BUILD=1 ;;
    --debug) DEBUG_BUILD=1 ;;
    --dev-home)
      shift
      DEV_HOME="${1:?missing path for --dev-home}"
      ;;
    --dev-home=*)
      DEV_HOME="${1#--dev-home=}"
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
  esac
  shift
done

if [[ "${DEBUG_BUILD}" -eq 1 ]]; then
  TARGET_DIR="${REPO_ROOT}/target/debug"
else
  TARGET_DIR="${REPO_ROOT}/target/release"
fi
APP_BIN="${TARGET_DIR}/memory-recall-app"
CLI_BIN="${TARGET_DIR}/mrecall"

build_bins() {
  if [[ "${SKIP_BUILD}" -eq 1 ]]; then
    echo "[SKIP] Skipping cargo build (--skip-build)."
    return
  fi
  local args=(build -p memory-gui -p memory-cli)
  if [[ "${DEBUG_BUILD}" -eq 0 ]]; then
    args+=(--release)
  fi
  echo "[BUILD] cargo ${args[*]}"
  (cd "${REPO_ROOT}" && cargo "${args[@]}")
}

resolve_cli() {
  if [[ -x "${CLI_BIN}" ]]; then
    echo "${CLI_BIN}"
  elif [[ -x "${STABLE_BIN_DIR}/mrecall" ]]; then
    echo "${STABLE_BIN_DIR}/mrecall"
  elif command -v mrecall >/dev/null 2>&1; then
    command -v mrecall
  else
    echo ""
  fi
}

backup_and_sync_skills() {
  if [[ ! -f "${REPO_SKILL}" ]]; then
    echo "[WARN] Repo SKILL.md not found: ${REPO_SKILL}"
    return
  fi
  mkdir -p "${SKILL_BACKUP_DIR}"
  local targets=(
    "${HOME}/.claude/skills/memory-recall/SKILL.md"
    "${HOME}/.codex/skills/memory-recall/SKILL.md"
    "${HOME}/.gemini/skills/memory-recall/SKILL.md"
    "${HOME}/.agents/skills/memory-recall/SKILL.md"
    "${HOME}/.cursor/skills/memory-recall/SKILL.md"
    "${HOME}/.zcode/skills/memory-recall/SKILL.md"
  )
  local need_manifest=1
  if [[ -f "${SKILL_MANIFEST}" ]]; then
    echo "[INFO] Preserving existing skill backup manifest: ${SKILL_MANIFEST}"
    need_manifest=0
  fi
  local idx=0
  for t in "${targets[@]}"; do
    if [[ -f "${t}" ]]; then
      if [[ "${need_manifest}" -eq 1 ]]; then
        local bak="${SKILL_BACKUP_DIR}/SKILL.${idx}.bak.md"
        cp -f "${t}" "${bak}"
        printf '%s\t%s\n' "${t}" "${bak}" >> "${SKILL_MANIFEST}"
        idx=$((idx + 1))
      fi
      cp -f "${REPO_SKILL}" "${t}"
      echo "[SKILL] Synced ${t}"
    fi
  done
}

restore_skills() {
  if [[ ! -f "${SKILL_MANIFEST}" ]]; then
    return
  fi
  while IFS=$'\t' read -r target backup; do
    if [[ -n "${backup}" && -f "${backup}" ]]; then
      mkdir -p "$(dirname "${target}")"
      cp -f "${backup}" "${target}"
      rm -f "${backup}"
      echo "[SKILL] Restored ${target}"
    fi
  done < "${SKILL_MANIFEST}"
  rm -f "${SKILL_MANIFEST}"
}

do_restore() {
  local cli
  cli="$(resolve_cli)"
  if [[ -n "${cli}" ]]; then
    "${cli}" dev restore || true
  else
    rm -f "${PROD_HOME}/.dev-home-override"
  fi
  restore_skills
}

case "${MODE}" in
  status)
    cli="$(resolve_cli)"
    if [[ -n "${cli}" ]]; then
      "${cli}" dev status
    else
      echo "mrecall binary not found." >&2
      exit 1
    fi
    echo "which -a mrecall:"
    which -a mrecall || true
    ;;
  restore)
    do_restore
    ;;
  sandbox)
    build_bins
    app_args=(--dev --dev-home "${DEV_HOME}")
    if [[ "${CLONE_PROD}" -eq 1 ]]; then
      app_args+=(--clone-prod)
    fi
    echo "[SANDBOX] Launching ${APP_BIN} ${app_args[*]}"
    echo "Run mrecall against this sandbox with:"
    echo "  export MEMORY_RECALL_HOME='${DEV_HOME}'"
    echo "  export PATH='${TARGET_DIR}:\$PATH'"
    exec "${APP_BIN}" "${app_args[@]}"
    ;;
  route)
    build_bins
    if [[ "${SYNC_SKILLS}" -eq 1 ]]; then
      backup_and_sync_skills
    fi
    trap 'echo "[ROUTE] Restoring production routing..."; do_restore' EXIT INT TERM
    app_args=(--dev --dev-home "${DEV_HOME}" --route-agents)
    if [[ "${CLONE_PROD}" -eq 1 ]]; then
      app_args+=(--clone-prod)
    fi
    echo "[ROUTE] External Agent Skill/Hook/MCP traffic routes to: ${DEV_HOME}"
    echo "[ROUTE] Production DB (${PROD_HOME}/memory.db) stays untouched."
    "${APP_BIN}" "${app_args[@]}"
    ;;
  *)
    echo "Unknown mode: ${MODE} (expected: sandbox | route | status | restore)" >&2
    exit 2
    ;;
esac
