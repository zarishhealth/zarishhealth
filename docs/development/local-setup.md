# Local development setup

This guide prepares the **Tauri desktop app** in `src-tauri/` with its frontend in `src-ui/`. It is written for first-time developers: take the steps in order, and stop if a command asks for administrator access or the computer is managed by your organization.

The separate root-level React/Vite preview app is optional. Its intended role is not yet confirmed, and it is not part of the normal Tauri setup. Docker is **not required** for this local-first development path.

> **Status:** The commands below were checked against repository manifests, CI configuration, and official documentation, but were not run as part of this documentation task. App startup and checks remain unverified until a repository owner runs them.

## 1. System prerequisites

Tauri needs operating-system components in addition to Node.js and Rust. These are different from the JavaScript and Rust packages installed later. Review the official [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your operating system and its distro-specific instructions.

| System | Desktop prerequisites | Notes for this repository |
| --- | --- | --- |
| Windows | Microsoft C++ Build Tools with **Desktop development with C++**; WebView2 runtime | WebView2 is included with Windows 10 version 1803 and later. For older Windows versions, check whether the runtime is present. This repository does not establish product support for every Windows version. |
| macOS | Xcode Command Line Tools | For desktop-only work, the command-line tools are sufficient; full Xcode is for mobile targets, which are outside this guide. This app's Tauri configuration sets a macOS minimum of **11.0**. That is the app configuration, not the general Tauri documentation's lower macOS prerequisite. |
| Debian/Ubuntu Linux | `libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev` | CI uses Ubuntu 24.04, but that does not establish support for every Linux distribution. Use the official guide for other distributions such as Fedora and Arch. |

OS prerequisites may require system-wide changes. Installing them is optional and user-directed: inspect any proposed command first. Do not use an automated or privileged install from this guide. If a command requests administrator rights, or the machine is organization-managed, stop and ask your system administrator or repository owner.

On macOS, the official desktop developer-tools command is:

```bash
xcode-select --install
```

Run it only if the tools are missing and you are authorized to install them. On Linux, use the official prerequisite page to select instructions for your distribution and review them before running anything; package installation may require administrator approval.

## 2. Install and check Node.js and npm

Install a supported Node.js release from the [official Node.js download page](https://nodejs.org/en/download). The root Vite 8 package requires **Node 20.19+ or Node 22.12+**; these are lower bounds, so later major versions that meet either floor are included. These versions also satisfy the separate `src-ui` Vite 5 package requirement. The Node constraint is documented in the [Vite 8.3.5 announcement](https://github.com/vitejs/vite/blob/v8.3.5/docs/blog/announcing-vite8.md#nodejs-support). CI provisions Node 20 for `src-ui`; that CI fact is not a separate operating-system support guarantee.

Open a new terminal (a text window for entering commands) and check the versions:

```bash
node --version
npm --version
```

`node --version` should show a version at or above `v20.19.0` or `v22.12.0` (for example, `v20.19.0`, `v22.12.0`, or a later major version that meets one of those floors). `npm --version` should print a version number. If either command says it cannot be found, Node.js/npm is not available in that terminal; finish the official installation or ask for help before continuing.

## 3. Install and check Rust

Install Rust using the official [Rust installation instructions](https://www.rust-lang.org/tools/install), which use `rustup`. Choose the stable toolchain to match CI. The repository declares Rust 1.78 as its minimum version, but stable is the recommended setup.

Check the installation:

```bash
rustc --version
cargo --version
rustup show active-toolchain
```

Each command should print a version or active toolchain rather than a “not found” error. `rustc` is the Rust compiler, `cargo` manages Rust projects, and `rustup` selects Rust toolchains. If formatting or lint checks later report missing components, install only those components with:

```bash
rustup component add rustfmt clippy
```

## 4. Install the `src-ui` frontend packages

From the repository's top-level folder, run:

```bash
npm --prefix src-ui ci
```

This uses the tracked `src-ui/package-lock.json` to install the frontend packages into that project. It does not install the separate root preview app. If npm reports an error, save the relevant error text and see [Troubleshooting](troubleshooting.md); do not delete or regenerate the lockfile as a first fix.

## 5. Install and check the Tauri CLI

The repository does not currently declare the Tauri CLI as an npm development dependency or package script. If it is not already available, the official Tauri v2 instructions list this Rust installation command:

```bash
cargo install tauri-cli --version "^2.0.0" --locked
```

This installs a command-line tool using Cargo and may take time. Review the official [Tauri prerequisites and setup guidance](https://v2.tauri.app/start/prerequisites/) and proceed only if you are authorized to install Rust tools. Then check:

```bash
cargo tauri --version
```

A printed version means the CLI can be found. If the command is not recognized, the CLI may not be installed or its executable directory may not be available to the current terminal.

## 6. Start the Tauri app

From the repository's top-level folder, run:

```bash
cd src-tauri
cargo tauri dev
```

This is the documented owner-run startup command, **not a command executed or verified in this task**. The app configuration tells Tauri to run `npm --prefix ../src-ui run dev`, which starts the frontend at `http://localhost:5173`, and uses `../src-ui/dist` for a built frontend. Tauri should launch the desktop application after its configured development command succeeds. If the terminal reports a missing OS component, that is a system-prerequisite issue; if it reports a missing JavaScript package, revisit Step 4.

To stop a running development app, use `Ctrl+C` in the terminal that started it.

## 7. Optional owner-run checks

These checks are optional for preparing a machine. They are exact project commands, but have **not** been run here. Run them from the repository's top-level folder when the repository owner asks you to verify changes.

Frontend checks:

```bash
npm --prefix src-ui run typecheck
npm --prefix src-ui run test
npm --prefix src-ui run build
```

The commands check TypeScript types, run frontend tests, and build the frontend respectively. A successful command exits without an error; the output may also summarize what was checked.

Rust checks:

```bash
(cd src-tauri && cargo fmt --all -- --check)
(cd src-tauri && cargo clippy --all-targets -- -D warnings)
(cd src-tauri && cargo test)
```

These check Rust formatting without changing files, lint all targets while treating warnings as errors, and run Rust tests. This checkout has no `src-tauri/Cargo.lock`, so the documented test command is `cargo test`, not `cargo test --locked`. Ask the repository owner before changing lockfile policy or using a different command.

## Optional: root browser preview

The repository also has a separate root `package.json` for a React/Vite browser preview. Its purpose is not yet known, so do not use it as the standard setup for the Tauri app. There is no tracked root `package-lock.json`, so a root install is not currently reproducible in the same way as the locked `src-ui` install. Ask the repository owner to confirm the preview's purpose and lockfile policy before installing or running it.

If the owner confirms that the preview is intended for your work, note that its `dev` script binds to `0.0.0.0` on port 3000 (all network interfaces), rather than only to your own computer. Confirm that exposure is appropriate before running it; do not assume it is a private local-only server.

## Need help?

See [Troubleshooting](troubleshooting.md) for how to distinguish toolchain, operating-system, and lockfile problems, and how to share logs safely.
