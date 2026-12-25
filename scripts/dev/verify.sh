#!/usr/bin/env bash
# Unified deterministic local verification entry for Saudade-Blog.
# Protects shared prod hosts by enforcing --release for Rust checks and checking free disk.
# Usage:
#   ./scripts/dev/verify.sh --frontend    # default: lint + typecheck + unit tests
#   ./scripts/dev/verify.sh --rust        # cargo fmt --check + clippy (--release)
#   ./scripts/dev/verify.sh --migrations  # migration registry self-test + workflow lint
#   ./scripts/dev/verify.sh --all         # frontend + migrations + rust
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd -P)"
cd "$repo_root"

mode="${1:---frontend}"
case "$mode" in
  --frontend|--rust|--migrations|--all) ;;
  -h|--help)
    sed -n '2,8p' "$0"
    exit 0
    ;;
  *)
    echo "Unknown option: $mode (expected --frontend, --rust, --migrations, or --all)" >&2
    exit 2
    ;;
esac

check_disk_guard() {
  local avail_kb
  avail_kb="$(df -Pk "$repo_root" | awk 'NR==2 {print $4}')"
  if [[ -n "$avail_kb" && "$avail_kb" -lt 2097152 ]]; then
    echo "ABORT: less than 2 GiB free disk space ($(awk "BEGIN{printf \"%.2f\", $avail_kb/1048576}") GiB); refusing heavy build." >&2
    exit 1
  fi
}

run_frontend() {
  echo "==> [frontend 1/5] ESLint (quiet errors)"
  (cd "$repo_root/frontend" && npx eslint --quiet .)
  echo "==> [frontend 2/5] TypeScript typecheck"
  (cd "$repo_root/frontend" && npm run typecheck && npm run typecheck:unit)
  echo "==> [frontend 3/5] Legacy contract suites"
  (cd "$repo_root/frontend" && npm run test:legacy)
  echo "==> [frontend 4/5] Unit tests (vitest)"
  (cd "$repo_root/frontend" && npm run test:unit)
  echo "==> [frontend 5/5] Widget lock check"
  if [[ -d "$repo_root/../saudade-blog-agent/.git" ]]; then
    (cd "$repo_root/frontend" && WIDGET_REPO="$repo_root/../saudade-blog-agent" npm run fetch:widget:check)
  else
    (cd "$repo_root/frontend" && npm run fetch:widget:check)
  fi
}

run_migrations() {
  echo "==> [migrations] Schema registry & workflow checks"
  if [[ -f "$repo_root/scripts/migration/pg/ci_schema_files.py" ]]; then
    python3 "$repo_root/scripts/migration/pg/ci_schema_files.py" --self-test
  fi
  if [[ -x "$repo_root/scripts/ci/lint-workflows.sh" ]]; then
    "$repo_root/scripts/ci/lint-workflows.sh"
  fi
}

run_rust() {
  check_disk_guard
  echo "==> [rust 1/2] rustfmt --check (changed .rs files)"
  local changed_rs=()
  mapfile -t changed_rs < <(git diff --name-only HEAD -- '*.rs' 2>/dev/null || true)
  if (( ${#changed_rs[@]} > 0 )); then
    for rs_file in "${changed_rs[@]}"; do
      [[ -f "$rs_file" ]] || continue
      if ! rustfmt --edition 2021 < "$rs_file" | diff -u --label "$rs_file" "$rs_file" --label "${rs_file} (formatted)" -; then
        echo "Format check failed for $rs_file (run: rustfmt --edition 2021 $rs_file)" >&2
        exit 1
      fi
    done
  else
    echo "No modified .rs files to format-check."
  fi
  echo "==> [rust 2/2] cargo clippy --lib --bins --release -- -D warnings"
  cargo clippy --ignore-rust-version --lib --bins --release -- -D warnings
}

case "$mode" in
  --frontend)
    run_frontend
    ;;
  --migrations)
    run_migrations
    ;;
  --rust)
    run_rust
    ;;
  --all)
    run_frontend
    run_migrations
    run_rust
    ;;
esac

echo "PASS: Saudade-Blog verification ($mode) succeeded."
