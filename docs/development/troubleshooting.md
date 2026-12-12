# Troubleshooting local development

Use this guide to identify which part of setup is failing before changing anything. The Tauri app has several separate prerequisites: Node/npm for `src-ui`, Rust/Cargo for the native app, the Tauri CLI, and operating-system build/webview components. A failure in one group does not necessarily mean the others are broken.

> **Verification status:** App startup and the setup/check commands have not been run as part of this documentation task. Treat them as owner-run instructions, not as confirmed successful results.

## First: capture the exact problem safely

1. Note the command you entered and the step where it stopped.
2. Copy the error message and a small amount of nearby terminal output. Include your operating system and version, and the output of relevant version checks (see below).
3. Remove personal details, usernames, private file paths, and other identifying information before sharing.
4. Share the sanitized details with the repository owner or the appropriate support channel.

**Never paste patient information or real PHI, credentials, passwords, access tokens, `.env` file contents, database files, or database contents into an issue, chat, or log excerpt.** Do not upload a full diagnostic bundle unless its contents have been reviewed and approved.

## Identify the failing layer

### Node.js or npm is missing or too old

Check:

```bash
node --version
npm --version
```

- “Command not found” or a similar message usually means the tool is not installed or not available in this terminal.
- The root Vite 8 package requires Node 20.19+ or Node 22.12+; these are lower bounds, so later major versions that meet either floor are included. Those versions also satisfy the separate `src-ui` Vite 5 frontend requirement. Install from the [official Node.js download page](https://nodejs.org/en/download), then open a new terminal and check again.
- CI uses Node 20 for `src-ui`; it does not establish the root preview app's role or an OS support policy.
- If the version is unsupported, use an official supported Node release rather than changing project manifests or lockfiles to make the error disappear.

### Rust or Cargo is missing

Check:

```bash
rustc --version
cargo --version
rustup show active-toolchain
```

If a command is missing, follow the official [Rust installation instructions](https://www.rust-lang.org/tools/install), using `rustup` and the stable toolchain. The project declares Rust 1.78 as its minimum, while CI uses stable. If checks specifically say `rustfmt` or `clippy` is unavailable, and you are authorized to manage your Rust installation, the components can be added with:

```bash
rustup component add rustfmt clippy
```

### Tauri reports a missing operating-system prerequisite

This is different from a missing npm package or Rust crate. Tauri builds need native components supplied by the operating system. Consult the official [Tauri v2 prerequisite guide](https://v2.tauri.app/start/prerequisites/) for current instructions:

- **Windows:** Check for Microsoft C++ Build Tools with **Desktop development with C++**, and the WebView2 runtime. WebView2 is included in Windows 10 version 1803 and later; older systems may need a separate runtime check. Repository files do not establish support for every Windows version.
- **macOS:** Desktop work needs Xcode Command Line Tools. This app configuration sets a macOS minimum of 11.0; the general Tauri prerequisite page may describe a different lower prerequisite. Do not confuse the two. Mobile targets and full Xcode are outside this desktop guide.
- **Debian/Ubuntu:** The official package list includes `libwebkit2gtk-4.1-dev`, `build-essential`, `curl`, `wget`, `file`, `libxdo-dev`, `libssl-dev`, `libayatana-appindicator3-dev`, and `librsvg2-dev`. For Fedora, Arch, or another distribution, use that guide's distro-specific instructions. CI's use of Ubuntu 24.04 is not proof of support for every Linux distro.

System package installation can change the computer and may need administrator access. Review instructions first. If a command requests admin rights, or your machine is organization-managed, stop and ask your administrator or the repository owner. Do not run guessed package commands or automated privileged installation.

### The `src-ui` install fails

The intended frontend install is:

```bash
npm --prefix src-ui ci
```

The `src-ui/package-lock.json` file is tracked; `npm ci` uses it to install the locked frontend dependency set. Check that you are in the repository's top-level folder and that the file is present. If npm reports a network, permission, or package error, preserve the relevant sanitized message and ask for help. Do not delete or regenerate the lockfile as a troubleshooting shortcut.

This frontend install is separate from the root browser preview project. Do not run a root `npm install` as a substitute.

### Root preview install or run is unclear

The root `package.json` is a separate React/Vite browser preview, distinct from the Tauri app's `src-ui`. Its intended product role is unknown, and this checkout has no tracked root `package-lock.json`. That means the root install is not reproducible from a committed lockfile as-is. Ask the repository owner to confirm the preview's purpose and lockfile policy before installing or running it.

If the owner confirms the root preview is appropriate, be aware its `dev` script binds to `0.0.0.0` on port 3000, making it listen on all network interfaces. Confirm this is acceptable for your machine and network before starting it.

### Rust test command mentions `--locked`

This checkout has no `src-tauri/Cargo.lock`. CI runs `cargo test --locked` only when that lockfile exists, and otherwise uses plain `cargo test`. The current documented owner-run command for this checkout is:

```bash
(cd src-tauri && cargo test)
```

`CONTRIBUTING.md` still contains the `--locked` form and is planned for reconciliation in Task 6; do not edit it as part of local troubleshooting. Ask the repository owner before creating a lockfile or changing the project's lockfile policy.

### `cargo tauri` is not found

Check:

```bash
cargo tauri --version
```

The repository does not currently declare the Tauri CLI in an npm package script or development dependency. If it is not installed, consult the [official Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/); the documented Cargo installation command is:

```bash
cargo install tauri-cli --version "^2.0.0" --locked
```

Review it and confirm you are authorized to install Rust tools before proceeding. If installation succeeded but the command remains unavailable, start a new terminal and ask the repository owner for help with the Cargo executable path. Do not change project configuration to work around a local PATH issue.

## Safe next steps

- Keep a record of which check failed and its exact sanitized output; do not repeatedly run commands that request elevated access.
- Do not change source code, dependency manifests, or lockfiles solely to suppress an unexplained setup error.
- If asked to run optional checks, use the commands in [Local development setup](local-setup.md). Those commands and application startup remain unverified until the repository owner runs them and reports the results.
- Docker is not required for the documented local-first development path.
