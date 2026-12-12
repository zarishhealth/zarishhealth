#!/usr/bin/env bash
# Process-level smoke tests for scripts/dev/setup.sh. No real package manager is run.
set -uo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/../../.." && pwd)"
SETUP="$REPO_ROOT/scripts/dev/setup.sh"

if [[ ! -f "$SETUP" ]]; then
  printf 'FAIL: setup entrypoint is missing: %s\n' "$SETUP" >&2
  printf 'These smoke tests are written first; implement the entrypoint before rerunning.\n' >&2
  exit 1
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/setup-smoke.XXXXXX")" || exit 1
trap 'rm -rf -- "$TMP"' EXIT HUP INT TERM
FAKE="$TMP/bin"
mkdir -p "$FAKE"
FAILURES=0
RUNS=0

cat >"$FAKE/node" <<'FAKE_NODE'
#!/bin/sh
printf '%s\n' "${NODE_VERSION:-v22.12.0}"
FAKE_NODE
cat >"$FAKE/npm" <<'FAKE_NPM'
#!/bin/sh
printf '%s\n' "$*" >>"$NPM_LOG"
FAKE_NPM
cat >"$FAKE/rustc" <<'FAKE_RUSTC'
#!/bin/sh
printf '%s\n' "${RUSTC_VERSION:-rustc 1.78.0}"
FAKE_RUSTC
cat >"$FAKE/cargo" <<'FAKE_CARGO'
#!/bin/sh
printf '%s\n' "${CARGO_VERSION:-cargo 1.78.0}"
FAKE_CARGO
chmod +x "$FAKE/node" "$FAKE/npm" "$FAKE/rustc" "$FAKE/cargo"
# Trap any accidental installer/admin invocation; these stubs never install anything.
for command in sudo apt apt-get dnf yum pacman brew choco winget; do
  cat >"$FAKE/$command" <<'FAKE_BLOCK'
#!/bin/sh
printf 'UNSAFE-COMMAND %s %s\n' "$(basename "$0")" "$*" >>"$NPM_LOG"
exit 97
FAKE_BLOCK
  chmod +x "$FAKE/$command"
done
export PATH="$FAKE:$PATH"
export NPM_LOG="$TMP/npm.log"
: >"$NPM_LOG"

fail() { printf 'FAIL: %s\n' "$*" >&2; FAILURES=$((FAILURES + 1)); }
pass() { printf 'PASS: %s\n' "$*"; }
run_setup() {
  RUNS=$((RUNS + 1))
  (cd "$REPO_ROOT" && printf '%s' "${CONFIRM_INPUT:-}" | env PATH="$FAKE" NODE_VERSION="${NODE_VERSION:-v22.12.0}" RUSTC_VERSION="${RUSTC_VERSION:-rustc 1.78.0}" CARGO_VERSION="${CARGO_VERSION:-cargo 1.78.0}" NPM_LOG="$NPM_LOG" /bin/bash "$SETUP" "$@") >"$TMP/out.$RUNS" 2>&1
  RUN_STATUS=$?
}
contains() { grep -Eiq -- "$1" "$TMP/out.$RUNS"; }
contains_literal() { grep -Fqi -- "$1" "$TMP/out.$RUNS"; }
no_npm_calls() { [[ ! -s "$NPM_LOG" ]]; }

# Missing node; PATH contains the fake node by default, so hide it in a dedicated view.
mkdir "$TMP/no-node"
for c in npm rustc cargo sudo apt apt-get dnf yum pacman brew choco winget; do ln -s "$FAKE/$c" "$TMP/no-node/$c"; done
run_no_node() {
  RUNS=$((RUNS + 1))
  (cd "$REPO_ROOT" && env PATH="$TMP/no-node" NODE_VERSION= NPM_LOG="$NPM_LOG" /bin/bash "$SETUP") >"$TMP/out.$RUNS" 2>&1
  RUN_STATUS=$?
}
run_no_node
if [[ $RUN_STATUS -ne 0 ]] && contains 'node|missing|not found|install'; then pass 'missing Node is clearly reported with nonzero status'; else fail 'missing Node must be reported clearly and return nonzero'; fi
if no_npm_calls; then pass 'missing-Node preflight never invokes npm'; else fail 'npm was invoked during missing-Node preflight'; fi

# Report-only default: diagnostics/version reporting, no npm invocation.
: >"$NPM_LOG"
export NODE_VERSION=v22.12.0
run_setup
if [[ $RUN_STATUS -eq 0 ]] && contains 'v22\.12\.0' && contains 'rustc 1\.78\.0' && contains 'cargo 1\.78\.0'; then pass 'default mode reports exact Node and Rust tool versions'; else fail 'default mode should succeed and report exact Node, rustc, and cargo versions'; fi
if no_npm_calls; then pass 'default report-only mode does not call npm'; else fail 'default mode called npm'; fi

for version in v20.19.0 v22.12.0 v24.0.0; do
  : >"$NPM_LOG"; export NODE_VERSION="$version"; run_setup
  if [[ $RUN_STATUS -eq 0 ]] && contains_literal "$version"; then pass "supported Node $version accepted"; else fail "supported Node $version must be accepted and reported exactly"; fi
  if no_npm_calls; then pass "Node $version report-only check does not install"; else fail "Node $version check called npm"; fi
done
for version in v20.18.1 v22.11.9; do
  : >"$NPM_LOG"; export NODE_VERSION="$version"; run_setup
  minimum=20\.19
  [[ $version == v22.11.9 ]] && minimum=22\.12
  if [[ $RUN_STATUS -ne 0 ]] && contains "$minimum"; then pass "too-old Node $version rejected with its exact minimum"; else fail "too-old Node $version must return nonzero and report minimum $minimum"; fi
  if no_npm_calls; then pass "unsupported Node $version never installs"; else fail "unsupported Node $version called npm"; fi
done

# Missing Rust/cargo: hide both tools while retaining Node/npm and installer blockers.
mkdir "$TMP/no-rust"
for c in node npm sudo apt apt-get dnf yum pacman brew choco winget; do ln -s "$FAKE/$c" "$TMP/no-rust/$c"; done
: >"$NPM_LOG"
RUNS=$((RUNS + 1))
(cd "$REPO_ROOT" && env PATH="$TMP/no-rust" NODE_VERSION=v22.12.0 NPM_LOG="$NPM_LOG" /bin/bash "$SETUP") >"$TMP/out.$RUNS" 2>&1
RUN_STATUS=$?
if [[ $RUN_STATUS -ne 0 ]] && contains 'rustc|cargo'; then pass 'missing Rust compiler/cargo is reported with nonzero status'; else fail 'missing Rust compiler/cargo must be reported with nonzero status'; fi
if no_npm_calls; then pass 'missing-Rust report-only check does not install'; else fail 'missing-Rust check called npm'; fi

for badarg in --smoke-invalid-option; do
  : >"$NPM_LOG"; NODE_VERSION=v22.12.0; run_setup "$badarg"
  if [[ $RUN_STATUS -ne 0 ]] && contains 'unknown|invalid|option|usage'; then pass "unknown option $badarg fails clearly"; else fail "unknown option $badarg must fail clearly"; fi
  if no_npm_calls; then pass "unknown option $badarg never installs"; else fail "unknown option $badarg called npm"; fi
done

# Decline confirmation. Use yes/no consistently with the documented prompt.
: >"$NPM_LOG"; export NODE_VERSION=v22.12.0 CONFIRM_INPUT=$'n\n'
run_setup --install-ui
if [[ $RUN_STATUS -eq 0 ]] && contains 'cancel|declin|no|confirm|install'; then pass '--install-ui refusal/cancel path completes with clear prompt'; else fail '--install-ui refusal should be a clear, non-error cancellation'; fi
if no_npm_calls; then pass 'declining --install-ui does not call npm'; else fail 'declining --install-ui called npm'; fi

: >"$NPM_LOG"; export CONFIRM_INPUT=$'y\n'
run_setup --install-ui
if [[ $RUN_STATUS -eq 0 ]] && [[ "$(cat "$NPM_LOG")" == 'ci --prefix src-ui' ]]; then pass 'accepted --install-ui calls only npm ci --prefix src-ui exactly once'; else fail 'acceptance must call only npm ci --prefix src-ui exactly once'; fi
if ! grep -Eq 'UNSAFE-COMMAND|(^|[[:space:]])(sudo|apt|apt-get|dnf|yum|pacman|brew|choco|winget)([[:space:]]|$)' "$NPM_LOG"; then pass 'no real installer/admin command was invoked'; else fail 'installer/admin command was invoked'; fi

if [[ $FAILURES -eq 0 ]]; then printf '\nAll setup smoke checks passed (%d process invocations).\n' "$RUNS"; exit 0; fi
printf '\n%d setup smoke check(s) failed (%d process invocations).\n' "$FAILURES" "$RUNS" >&2
exit 1
