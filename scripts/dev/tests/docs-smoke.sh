#!/usr/bin/env bash
# Check required onboarding files and local Markdown link targets. Never run document commands.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
exec python3 - "$repo_root" <<'PY'
from pathlib import Path
import re
import sys
from urllib.parse import unquote, urlsplit

root = Path(sys.argv[1]).resolve()
required = [
    "AGENTS.md",
    "README.md",
    "CONTRIBUTING.md",
    "CAPABILITY_MAP.md",
    "docs/architecture/overview.md",
    "docs/architecture/domain-catalog.md",
    "docs/architecture/tech-stack.md",
    "docs/development/local-setup.md",
    "docs/development/troubleshooting.md",
    "scripts/dev/README.md",
    "scripts/dev/setup.sh",
    "scripts/dev/setup.ps1",
]
errors = []
for name in required:
    if not (root / name).is_file():
        errors.append(f"required file missing: {name}")

link_pattern = re.compile(r"!??\[[^\]]*\]\(\s*(?:<([^>]+)>|([^\s)]+))(?:\s+[^)]*)?\)")
# Generated/sample snapshots have stale links and are not canonical project docs.
markdown_files = sorted(
    p for p in root.rglob("*.md")
    if ".git" not in p.parts and "public/assets/aistudio" not in p.as_posix()
)
for source in markdown_files:
    text = source.read_text(encoding="utf-8")
    for match in link_pattern.finditer(text):
        target = match.group(1) or match.group(2)
        parsed = urlsplit(target)
        if parsed.scheme or parsed.netloc or not parsed.path:
            continue
        decoded = unquote(parsed.path)
        destination = (source.parent / decoded).resolve()
        if not destination.exists():
            line = text.count("\n", 0, match.start()) + 1
            errors.append(f"{source.relative_to(root)}:{line}: missing local target {decoded!r}")

if errors:
    print("Documentation smoke check failed:")
    print("\n".join(f"- {error}" for error in errors))
    sys.exit(1)
print(f"Documentation smoke check passed: {len(required)} required files; local targets in {len(markdown_files)} Markdown files.")
PY
