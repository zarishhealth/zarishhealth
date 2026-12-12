#!/usr/bin/env bash
# Report local development prerequisites; only install src-ui packages after explicit opt-in.
set -u

usage() {
  cat <<'USAGE'
Usage: bash scripts/dev/setup.sh [--help] [--install-ui]

Default: report prerequisite versions and repository checks only.
--install-ui: after a successful preflight, ask before running npm ci --prefix src-ui.
No OS packages, administrator privileges, app commands, or database operations are run.
USAGE
}

install_ui=0
for argument in "$@"; do
  case "$argument" in
    --help|-h)
      usage
      exit 0
      ;;
    --install-ui)
      install_ui=1
      ;;
    *)
      printf 'Unknown option: %s\n' "$argument" >&2
      usage >&2
      exit 2
      ;;
  esac
done

script_path=${BASH_SOURCE[0]}
case "$script_path" in
  /*) ;;
  *) script_path="$PWD/$script_path" ;;
esac
script_dir=${script_path%/*}
if ! repo_root=$(cd "$script_dir/../.." 2>/dev/null && pwd); then
  printf 'ERROR: Could not locate the repository root from this script.\n' >&2
  exit 2
fi

status=0
printf 'Zarish Health development preflight (report-only by default)\n'
printf 'Repository: %s\n\n' "$repo_root"

node_version=''
if command -v node >/dev/null 2>&1; then
  if node_version=$(node --version 2>&1); then
    printf 'Node.js: %s\n' "$node_version"
    if [[ "$node_version" =~ ^v?([0-9]+)\.([0-9]+)\.([0-9]+) ]]; then
      node_major=${BASH_REMATCH[1]}
      node_minor=${BASH_REMATCH[2]}
      node_supported=0
      if (( 10#$node_major == 20 && 10#$node_minor >= 19 )); then
        node_supported=1
      elif (( 10#$node_major == 22 && 10#$node_minor >= 12 )); then
        node_supported=1
      elif (( 10#$node_major > 22 )); then
        node_supported=1
      fi
      if (( node_supported )); then
        printf 'Node.js version requirement: satisfied (20.19+, 22.12+, or a later major).\n'
      else
        printf 'ERROR: Node.js %s is below the supported floor; use 20.19+ or 22.12+ (later majors qualify).\n' "$node_version" >&2
        status=1
      fi
    else
      printf 'ERROR: Could not parse the Node.js version output.\n' >&2
      status=1
    fi
  else
    printf 'ERROR: Could not run node --version: %s\n' "$node_version" >&2
    status=1
  fi
else
  printf 'ERROR: Node.js is missing (node was not found on PATH). Install it from https://nodejs.org/en/download/.\n' >&2
  status=1
fi

if command -v npm >/dev/null 2>&1; then
  printf 'npm: available (version command is not run in report-only mode).\n'
else
  printf 'ERROR: npm was not found on PATH; install the Node.js distribution that includes npm.\n' >&2
  status=1
fi

rustc_version=''
if command -v rustc >/dev/null 2>&1; then
  if rustc_version=$(rustc --version 2>&1); then
    printf 'Rust compiler: %s\n' "$rustc_version"
    if [[ "$rustc_version" =~ rustc[[:space:]]+([0-9]+)\.([0-9]+)\.([0-9]+) ]]; then
      rust_major=${BASH_REMATCH[1]}
      rust_minor=${BASH_REMATCH[2]}
      if (( 10#$rust_major > 1 || (10#$rust_major == 1 && 10#$rust_minor >= 78) )); then
        printf 'Rust minimum version: satisfied (1.78, as declared by src-tauri/Cargo.toml).\n'
      else
        printf 'ERROR: Rust %s is below the declared minimum 1.78.\n' "$rustc_version" >&2
        status=1
      fi
    else
      printf 'ERROR: Could not parse rustc version output.\n' >&2
      status=1
    fi
  else
    printf 'ERROR: Could not run rustc --version: %s\n' "$rustc_version" >&2
    status=1
  fi
else
  printf 'ERROR: rustc was not found on PATH. Install Rust using https://www.rust-lang.org/tools/install/.\n' >&2
  status=1
fi

cargo_version=''
if command -v cargo >/dev/null 2>&1; then
  if cargo_version=$(cargo --version 2>&1); then
    printf 'Cargo: %s\n' "$cargo_version"
    if [[ "$cargo_version" =~ cargo[[:space:]]+([0-9]+)\.([0-9]+)\.([0-9]+) ]]; then
      cargo_major=${BASH_REMATCH[1]}
      cargo_minor=${BASH_REMATCH[2]}
      if (( 10#$cargo_major > 1 || (10#$cargo_major == 1 && 10#$cargo_minor >= 78) )); then
        printf 'Cargo minimum version: satisfied.\n'
      else
        printf 'ERROR: Cargo %s is below the declared Rust toolchain minimum 1.78.\n' "$cargo_version" >&2
        status=1
      fi
    else
      printf 'ERROR: Could not parse cargo version output.\n' >&2
      status=1
    fi
  else
    printf 'ERROR: Could not run cargo --version: %s\n' "$cargo_version" >&2
    status=1
  fi
else
  printf 'ERROR: cargo was not found on PATH. Install Rust using https://www.rust-lang.org/tools/install/.\n' >&2
  status=1
fi

if [[ -f "$repo_root/src-ui/package.json" ]]; then
  printf 'Tauri-facing frontend manifest: found (src-ui/package.json).\n'
else
  printf 'ERROR: src-ui/package.json is missing; the expected UI project was not found.\n' >&2
  status=1
fi
if [[ -f "$repo_root/src-ui/package-lock.json" ]]; then
  printf 'Locked UI dependency manifest: found (src-ui/package-lock.json).\n'
else
  printf 'ERROR: src-ui/package-lock.json is missing; a locked UI install is unavailable.\n' >&2
  status=1
fi

printf '\nNative desktop prerequisites are not checked or installed by this script. Review the official Tauri v2 guide: https://v2.tauri.app/start/prerequisites/\n'
printf 'This script does not install OS packages, request administrator access, start the app, or access a database.\n'
if (( status != 0 )); then
  printf '\nPreflight found prerequisite issues; no package installation was run.\n' >&2
  exit 1
fi
printf '\nPreflight result: required toolchains and the locked src-ui project are present.\n'

if (( install_ui == 0 )); then
  printf 'No packages were installed. To opt in, rerun with --install-ui.\n'
  exit 0
fi

printf '\nThis will run: npm ci --prefix src-ui\n'
printf 'npm ci can replace src-ui/node_modules, download dependencies, and run package lifecycle scripts. Continue? [y/N] '
IFS= read -r answer || answer=''
case "$answer" in
  [yY]|[yY][eE][sS]) ;;
  *)
    printf 'Cancelled; no UI packages were installed.\n'
    exit 0
    ;;
esac

cd "$repo_root" || exit 2
printf 'Installing the locked src-ui dependencies only...\n'
if npm ci --prefix src-ui; then
  printf 'UI dependency installation completed.\n'
  exit 0
else
  install_status=$?
  printf 'ERROR: npm ci --prefix src-ui failed with status %s.\n' "$install_status" >&2
  exit "$install_status"
fi
