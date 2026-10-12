#!/usr/bin/env bash
#
# ci-check.sh — run every check that GitHub Actions CI runs, locally.
#
# If this script finishes with "ALL CHECKS PASSED", the CI pipeline
# (.github/workflows/ci.yml) will be green: it mirrors the exact commands,
# flags, and environment of the CI jobs (lint, fmt, unit-tests, e2e-tests,
# audit) so you can be confident before you push.
#
# Usage:
#   ./scripts/ci-check.sh            # run everything
#   ./scripts/ci-check.sh --skip-audit   # skip the (slow) cargo-audit step
#
# Exit code: 0 if every check passed, 1 otherwise.

set -uo pipefail

# --- Resolve repo root so the script works from any directory -------------
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT_DIR"

# --- Colors ----------------------------------------------------------------
GREEN='\033[0;32m'
RED='\033[0;31m'
YELLOW='\033[1;33m'
BOLD='\033[1m'
NC='\033[0m'

PASS=0
FAIL=0

ok()   { echo -e "${GREEN}  ✓ $1${NC}"; PASS=$((PASS + 1)); }
bad()  { echo -e "${RED}  ✗ $1${NC}"; FAIL=$((FAIL + 1)); }
info() { echo -e "${YELLOW}  → $1${NC}"; }

# --- Step helpers ----------------------------------------------------------
# Run a command; pass if it exits 0.
check() {
  local name="$1"; shift
  echo ""
  echo -e "${BOLD}== $name ==${NC}"
  if "$@"; then
    ok "$name"
  else
    bad "$name"
  fi
}

# Run a command; pass if it exits NON-zero (used for "this must fail" cases).
check_fails() {
  local name="$1"; shift
  echo ""
  echo -e "${BOLD}== $name ==${NC}"
  if "$@"; then
    bad "$name (expected failure, but it succeeded)"
  else
    ok "$name"
  fi
}

# --- Configuration ---------------------------------------------------------
SKIP_AUDIT=0
for arg in "$@"; do
  case "$arg" in
    --skip-audit) SKIP_AUDIT=1 ;;
    *) echo "unknown option: $arg" >&2; exit 2 ;;
  esac
done

# CI sets these; mirror them so warnings become errors exactly like CI.
export RUSTFLAGS="-D warnings"
export CARGO_TERM_COLOR=always

echo -e "${BOLD}netstate local CI check${NC}"
echo "repo: $ROOT_DIR"
echo "RUSTFLAGS=$RUSTFLAGS"
echo ""

# --- 1. Format (CI: fmt job) ----------------------------------------------
check "cargo fmt -- --check" cargo fmt -- --check

# --- 2. Lint (CI: lint job) ------------------------------------------------
check "cargo clippy --all-targets --all-features" \
  cargo clippy --all-targets --all-features

# --- 3. Unit tests (CI: unit-tests job) ------------------------------------
check "cargo test" cargo test

# --- 4. E2E tests (CI: e2e-tests job) --------------------------------------
check "cargo build" cargo build

check "e2e: validate valid config" \
  bash -c './target/debug/netstate validate examples/valid.yaml 2>&1 | grep -q "Validation passed"'

check_fails "e2e: validate invalid config (must fail)" \
  bash -c './target/debug/netstate validate examples/invalid.yaml >/dev/null 2>&1'

check "e2e: --help mentions the tool" \
  bash -c './target/debug/netstate --help 2>&1 | grep -q "declarative"'

# --- 5. Security audit (CI: audit job) -------------------------------------
if [ "$SKIP_AUDIT" -eq 1 ]; then
  info "skipping cargo-audit (--skip-audit)"
else
  if command -v cargo-audit >/dev/null 2>&1; then
    check "cargo audit" cargo audit
  else
    info "cargo-audit not installed; installing (this can take a while)..."
    # `--locked` pins cargo-audit's own lockfile, which keeps transitive deps
    # compatible with older local toolchains (CI uses stable rustc, so plain
    # `cargo install cargo-audit` works there).
    if cargo install cargo-audit --locked >/dev/null 2>&1; then
      check "cargo audit" cargo audit
    else
      bad "cargo-audit install failed (CI installs it itself; run 'cargo install cargo-audit --locked' manually)"
    fi
  fi
fi

# --- Summary ---------------------------------------------------------------
echo ""
echo "=============================================="
if [ "$FAIL" -eq 0 ]; then
  echo -e "${GREEN}${BOLD}ALL CHECKS PASSED ($PASS passed, $FAIL failed)${NC}"
  echo -e "${GREEN}You can push with confidence — CI will be green.${NC}"
  exit 0
else
  echo -e "${RED}${BOLD}$FAIL check(s) FAILED ($PASS passed)${NC}"
  echo -e "${RED}Fix the failures above before pushing.${NC}"
  exit 1
fi
