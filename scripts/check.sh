#!/usr/bin/env bash
# Development checks: JS syntax check, cargo test, and clippy when installed.
set -euo pipefail
cd "$(dirname "$0")/.."

# cargo/rustup usually live in ~/.cargo/bin, which a non-login shell may not have on PATH.
export PATH="${CARGO_HOME:-${HOME:-/root}/.cargo}/bin:/root/.cargo/bin:$PATH"

echo "== node --check web/static/*.js (as ES modules) =="
tmp="$(mktemp -d)"
while IFS= read -r -d '' f; do
  base="$(echo "${f#web/static/}" | tr '/' '_' | sed 's/\.js$//')"
  cp "$f" "$tmp/$base.mjs"
  node --check "$tmp/$base.mjs"
done < <(find web/static -name '*.js' -print0)
rm -rf "$tmp"
if [ -f tests/e2e.mjs ]; then node --check tests/e2e.mjs; fi
echo "JS OK"

echo "== frontend node tests =="
node tests/i18n-catalog.mjs
node tests/frontend-modules.mjs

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
