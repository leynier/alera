#!/usr/bin/env bash
# Cargo target runner for run_rust_workspace_tests.sh. Cargo passes the test
# binary first, then the arguments after `--`.
set -euo pipefail

case "$(basename "$1")" in
  # Drives real PTYs and flakes when its own cases run in parallel.
  orchestration_review_regressions-*) exec "$@" --test-threads=1 ;;
  *) exec "$@" ;;
esac
