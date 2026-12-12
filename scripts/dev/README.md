# Local development preflight and setup

These helpers make a first checkout easier to inspect without changing the machine. They target the **Tauri desktop application** (`src-tauri/`) and its bundled frontend (`src-ui/`). The separate root-level React/Vite preview app is not installed or started by these scripts.

## Report-only preflight

From the repository root, choose the script for your shell:

```bash
bash scripts/dev/setup.sh
```

```powershell
pwsh -NoProfile -File .\scripts\dev\setup.ps1
```

On Windows PowerShell 5.1, use:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\dev\setup.ps1
```

Both scripts default to **report-only**. They check that Node.js, npm, `rustc`, and Cargo are available; report their versions; check the repository's Node and Rust minimums; and confirm that `src-ui/package.json` and the tracked `src-ui/package-lock.json` are present. The Node floor is 20.19+ or 22.12+; later major versions meeting the floor are accepted. The Rust minimum is 1.78, as declared in `src-tauri/Cargo.toml`.

The report-only path does not run npm, install packages, invoke an app/build/test command, install operating-system packages, request administrator privileges, access a database, or modify project files. Native Tauri prerequisites are intentionally **not auto-detected or installed**. Review the current [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your operating system. This repository's [local setup guide](../../docs/development/local-setup.md) summarizes the documented Windows, macOS, and Linux prerequisites; distro-specific instructions may differ.

## Optional `src-ui` dependency installation

Package installation requires a separate, explicit flag and a confirmation prompt. Canceling the prompt leaves dependencies uninstalled.

```bash
bash scripts/dev/setup.sh --install-ui
```

```powershell
pwsh -NoProfile -File .\scripts\dev\setup.ps1 -InstallUi
```

If you accept, the only command these helpers launch is:

```bash
npm ci --prefix src-ui
```

This uses the tracked `src-ui/package-lock.json`. `npm ci` can remove and recreate `src-ui/node_modules/`, download JavaScript dependencies, update npm's configured cache, and run package lifecycle scripts supplied by dependencies. It should not rewrite the lockfile, but inspect `git status` afterward. The scripts do not install the separate root preview app, the Tauri CLI, Rust components, or operating-system prerequisites. They do not run the app after installation.

The helpers never use `sudo`, an OS package manager, Docker, or a database. If required tools are missing, install them only through the official tool instructions and only when authorized to change the machine:

- [Node.js downloads](https://nodejs.org/en/download/)
- [Rust installation](https://www.rust-lang.org/tools/install/)
- [Tauri v2 platform prerequisites](https://v2.tauri.app/start/prerequisites/)

For common setup problems and safe log-sharing guidance, see [Troubleshooting](../../docs/development/troubleshooting.md). Do not share patient information, credentials, tokens, private keys, or database files in setup logs.

## Mock-only smoke tests

The tests in `scripts/dev/tests/` use temporary mock executables; the mocked `npm` only records arguments. They do not install dependencies or run the application. Run them with Bash on macOS/Linux or Windows PowerShell on Windows:

```bash
bash scripts/dev/tests/setup-smoke.sh
```

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\dev\tests\setup-smoke.ps1
```
