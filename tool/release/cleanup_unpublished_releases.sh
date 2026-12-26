#!/usr/bin/env bash

# Removes the draft releases and tags that a failed publish job left behind.
# A public release and its tag always stay: a re-run of the job skips the
# publish steps of the earlier attempt, so only GitHub knows what is public.

set -uo pipefail

if [[ "$#" -lt 2 ]]; then
  echo "Usage: $0 <repository> <tag>..." >&2
  exit 64
fi

repository="$1"
shift

readonly max_attempts=3

# Prints draft, public or absent. Fails when GitHub does not answer.
release_state() {
  local tag="$1"
  local output
  for ((attempt = 1; attempt <= max_attempts; attempt++)); do
    if output="$(gh release view "$tag" --repo "$repository" \
      --json isDraft --jq .isDraft 2>&1)"; then
      case "$output" in
        true) echo draft && return 0 ;;
        false) echo public && return 0 ;;
      esac
    elif [[ "$output" == *"release not found"* ]]; then
      echo absent
      return 0
    fi
    if ((attempt < max_attempts)); then
      sleep "$((attempt * 2))"
    fi
  done
  echo "$output" >&2
  return 1
}

delete_draft() {
  local tag="$1"
  local attempt
  for ((attempt = 1; attempt <= max_attempts; attempt++)); do
    if gh release delete "$tag" --repo "$repository" --yes; then
      return 0
    fi
    if [[ "$(release_state "$tag")" == "absent" ]]; then
      echo "::notice::Release $tag is already absent."
      return 0
    fi
    if ((attempt < max_attempts)); then
      echo "::warning::Failed to delete release $tag on attempt $attempt; retrying."
      sleep "$((attempt * 2))"
    fi
  done
  echo "::error::Failed to delete unpublished release $tag after $max_attempts attempts." >&2
  return 1
}

cleanup_failed=false
delete_refspecs=()
for tag in "$@"; do
  if ! state="$(release_state "$tag")"; then
    echo "::error::Could not read the state of release $tag; keeping it and its tag." >&2
    cleanup_failed=true
    continue
  fi
  case "$state" in
    public)
      echo "::notice::Release $tag is public; keeping it and its tag."
      continue
      ;;
    draft)
      delete_draft "$tag" || cleanup_failed=true
      ;;
  esac
  delete_refspecs+=(":refs/tags/$tag")
done

if ((${#delete_refspecs[@]} > 0)); then
  git push --atomic origin "${delete_refspecs[@]}" || cleanup_failed=true
fi
if [[ "$cleanup_failed" == "true" ]]; then
  exit 1
fi
