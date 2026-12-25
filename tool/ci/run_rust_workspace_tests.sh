#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "Usage: $0 [--no-run | --ignored <test name>]" >&2
  exit 64
}

cargo_args=()
test_args=()
case "$#:${1:-}" in
  0:) ;;
  1:--no-run) cargo_args=(--no-run) ;;
  # Runs one ignored test by its exact name, on the binaries already built.
  2:--ignored) test_args=("$2" -- --exact --ignored) ;;
  *) usage ;;
esac

# Fails the run if a test reaches the desktop keyring.
if [[ -z "${ALERA_SESSION_BUS_TRAPPED:-}" ]]; then
  export ALERA_SESSION_BUS_TRAPPED=1
  exec python3 "$(dirname "${BASH_SOURCE[0]}")/session_bus_trap.py" bash "${BASH_SOURCE[0]}" "$@"
fi
unset ALERA_SESSION_BUS_TRAPPED

# Check binaries are never distributed; release builds keep their real SHA.
export ALERA_BUILD_COMMIT=unknown
unset ALERA_BUILD_VERSION

# Every cargo test invocation MUST select the same packages and targets.
# Cargo unifies features over what is selected, so a second call with a
# narrower set (`--exclude`, `-p alera-cli`, or `--test` alone) recompiles the
# shared crates: running orchestration_review_regressions through its own call
# cost 3.5 to 4 minutes of each PR Checks run. Cargo already runs the test
# binaries one after another, so the runner only has to serialize the cases
# inside that one.
root="$(git rev-parse --show-toplevel)"
cd "$root/rust"

integration_tests=()
for file in alera-cli/tests/*.rs; do
  integration_tests+=(--test "$(basename "$file" .rs)")
done

# `--doc` cannot mix with other target selectors. This workspace has no
# rustdoc tests, so omitting `--doc` drops nothing.
cargo test --workspace --locked \
  --config "target.'cfg(all())'.runner=['bash', '$root/tool/ci/rust_test_runner.sh']" \
  --lib --bins "${integration_tests[@]}" \
  ${cargo_args[@]+"${cargo_args[@]}"} ${test_args[@]+"${test_args[@]}"}
