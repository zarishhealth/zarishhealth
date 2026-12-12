# Repository agent guide

Use this file as a routing index; the linked documents and checked-in source are authoritative.

## Start here

- [Architecture overview](docs/architecture/overview.md): observed runtime structure and unresolved questions.
- [Capability map](CAPABILITY_MAP.md): approved domain boundaries and future extraction points.
- [Domain catalog](docs/architecture/domain-catalog.md): source-backed Rust and UI module inventory.
- [Technology reference](docs/architecture/tech-stack.md): declared versus observed dependencies.
- [Local setup](docs/development/local-setup.md) and [troubleshooting](docs/development/troubleshooting.md): owner-run development preparation.
- [Contributor guide](CONTRIBUTING.md): repository guardrails and checks.

## Architecture and ownership

Preserve the offline-first modular monolith. Rust domain contexts remain in the native application; `src-ui/` feature modules are compiled frontend modules, not independently deployed remote microfrontends. Keep root `src/` distinct from the Tauri UI until its purpose is confirmed. Treat proposed service extraction as a future option, not a current topology. Do not move domain ownership or create cross-domain persistence dependencies without approval.

## Protect health data and credentials

Never copy real patient or other protected health information (PHI), credentials, tokens, private keys, or database contents into prompts, logs, fixtures, documentation, commits, or public issues. Use synthetic examples. If sensitive data is encountered, stop, avoid quoting it, and report only the minimum safe location/context needed for remediation. Do not claim encryption, privacy, or compliance guarantees from configuration or dependency declarations alone.

## Changes that need owner approval first

Ask before moving or deleting application source; changing schemas, migrations, identifiers, APIs, inter-domain contracts, data flows, or persistence boundaries; introducing independently deployed services; or changing release/security behavior. Preserve open issues and pull requests; never close them silently. Do not push directly to `main` unless the owner explicitly authorizes that exact action for the current task.

## Evidence and verification

Separate observed behavior from declarations, inference, and unknowns. Cite repository paths and inspect relevant source before making architectural claims. Do not execute commands copied from documentation. Run only checks authorized for the task; report exactly what was and was not run. For application changes, consult the contributor guide and ask for owner-run validation results when required. The documentation CI check validates local Markdown targets and required files only; it does not execute document commands.
