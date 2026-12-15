#!/bin/bash
# Linux gate for Orbit: fmt, clippy and tests on a Linux copy of the tree.
# Run inside WSL or a Linux VM:  bash scripts/linux-check.sh [repo-path]
# From Windows:  wsl -d Ubuntu-24.04 -- bash /mnt/c/<repo>/scripts/linux-check.sh /mnt/c/<repo>
# Builds in ~/orbit-check, not on /mnt/c (slow, and the Windows target/ must not be shared).
set -euo pipefail
repo="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
work="$HOME/orbit-check"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

mkdir -p "$work"
rm -rf "$work/src/crates" "$work/src/ui" "$work/data"
# orbit-core embeds data/i18n, so data/ must come along with src/.
tar -C "$repo" --exclude=./src/target -cf - src data | tar -xf - -C "$work"
cd "$work/src"

# shortcut: only the crates with no Windows code until orbit-linux lands (#26), then --workspace.
pkgs=(-p orbit-core -p orbit-providers -p orbit-agent)

cargo fmt --all -- --check
cargo clippy "${pkgs[@]}" --all-targets -- -D warnings
cargo test "${pkgs[@]}" 2>&1 | tee "$work/test.log" | grep -E "^test result|FAILED|panicked" || true
grep -qE "FAILED|^error" "$work/test.log" && { echo "linux-check: fail"; exit 1; }
total=$(grep -oE "^test result: ok\. [0-9]+ passed" "$work/test.log" | awk '{s+=$4} END {print s}')
echo "linux-check: ok ($total tests passed on $(. /etc/os-release && echo "$PRETTY_NAME"))"
