#!/usr/bin/env bash
# The full CI gate, runnable before any push. Mirrors the ci workflow's jobs
# so a push that passes here cannot turn main red on style/lint/test grounds
# (measured 2026-12-16: the v0.1.5 tag rode a fmt drift that only the release
# run caught, days after the commits that caused it).
#
# Usage: ops/gate.sh [--fast]    --fast skips the release build
set -euo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

step() { printf '== %s\n' "$1"; }

step "cargo fmt --check"
cargo fmt --all -- --check

step "workspace tests"
cargo test -p ft2-core --lib
cargo test -p ft2-gui

step "clippy (0 errors is the gate)"
errors=$(cargo clippy -p ft2-gui -p ft2-core --all-targets --message-format short 2>&1 | grep -cE "^error" || true)
[ "$errors" = "0" ] || { cargo clippy -p ft2-gui -p ft2-core --all-targets 2>&1 | grep -E "^error" -A6 | head -40; exit 1; }

if [ "${1:-}" != "--fast" ]; then
    step "release build (0 warnings)"
    out=$(cargo build --release -p ft2-gui 2>&1)
    echo "$out" | grep -cE "^warning|^error" | grep -qv '^0$' && { echo "$out" | grep -E "^warning|^error" | head; exit 1; } || true
fi

step "workflow yaml parses"
python3 - <<'EOF'
import glob, sys
try:
    import yaml
except ImportError:
    sys.exit(0)  # same rule as ci: python without pyyaml passes
for f in glob.glob('.github/workflows/*.yml'):
    yaml.safe_load(open(f))
EOF

step "packaging lint"
sh ops/lint-packaging.sh

step "gate green"
