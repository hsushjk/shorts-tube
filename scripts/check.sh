#!/usr/bin/env bash
# Development checks: JS syntax check, cargo test, and clippy when installed.
set -euo pipefail
cd "$(dirname "$0")/.."

echo "== node --check web/static/*.js (as ES modules) =="
tmp="$(mktemp -d)"
for f in web/static/*.js; do
  base="$(basename "$f" .js)"
  cp "$f" "$tmp/$base.mjs"
  node --check "$tmp/$base.mjs"
done
rm -rf "$tmp"
if [ -f tests/e2e.mjs ]; then node --check tests/e2e.mjs; fi
echo "JS OK"

echo "== eslint web/static =="
if [ ! -d web/node_modules ]; then
  (cd web && npm ci --silent --no-audit --no-fund)
fi
(cd web && npx --no-install eslint static)
echo "eslint OK"

echo "== cargo test =="
cargo test --release

if command -v cargo >/dev/null 2>&1; then
  echo "== cargo clippy =="
  if cargo clippy --version >/dev/null 2>&1; then
    cargo clippy --release --all-targets -- -D warnings
    echo "clippy OK"
  else
    echo "cargo-clippy not installed, skipping (install with: rustup component add clippy)"
  fi
fi
echo "All checks passed"
