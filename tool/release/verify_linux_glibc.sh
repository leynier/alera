#!/usr/bin/env bash
# Fails when a file needs a newer glibc than the oldest system we support. The
# build image decides that, and nothing else shows it before a person's app does
# not start.
set -euo pipefail

target="${1:?file or directory is required}"
# Ubuntu 24.04. Debian 13 and Fedora are newer.
supported="2.39"

files="$(grep -raolE 'GLIBC_2\.[0-9]+' "$target" || true)"
if [[ -z "$files" ]]; then
  echo "::error::No file below $target names a glibc version." >&2
  exit 1
fi
failed=0
while IFS= read -r file; do
  needed="$(grep -aohE 'GLIBC_2\.[0-9]+' "$file" | sed 's/GLIBC_//' | sort -uV | tail -n 1)"
  if [[ "$(printf '%s\n%s\n' "$needed" "$supported" | sort -V | tail -n 1)" != "$supported" ]]; then
    echo "::error::$file needs glibc $needed, newer than the supported $supported." >&2
    failed=1
  fi
done <<<"$files"
exit "$failed"
