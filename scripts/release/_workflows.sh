# release/_workflows.sh — read the repo's release workflows and tags. SOURCE this, do not execute it.
# shellcheck shell=bash
# A release workflow is .github/workflows/release-*.yml, copied from the project-release skill. Its
# top-level env says what it publishes, one `  KEY: value` line each:
#   PART         the part's name: the release's title, and the start of its files' names
#   RELEASE      npm · crate · pypi · image · files · desktop
#   TAG_PREFIX   what stands before the version in the part's tag, such as ui/v, or v for the product

RELEASE_KINDS="npm crate pypi image files desktop"

# release_workflows — each release workflow's path, one per line, sorted; nothing when there is none.
release_workflows() {
  local f
  for f in "$CTL_ROOT"/.github/workflows/release-*.yml; do [[ -f $f ]] && printf '%s\n' "${f#"$CTL_ROOT"/}"; done
  return 0
}

# workflow_env <file> <KEY> — the value of the top-level env key, without its comment; empty when absent.
workflow_env() {
  awk -v key="$2" '
    /^env:[[:space:]]*$/ { inside = 1; next }
    /^[^[:space:]#]/ { inside = 0 }
    inside && $0 ~ "^  " key ":" {
      v = $0; sub("^  " key ":[[:space:]]*", "", v); sub(/[[:space:]]+#.*$/, "", v); gsub(/^["\047]|["\047]$/, "", v)
      print v; exit }' "$CTL_ROOT/$1"
}

# is_version <text> — 0 for x.y.z, the only form a release takes.
is_version() { [[ $1 =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; }

# tagged_versions <tag prefix> [git tag flags…] — each x.y.z the prefix's tags hold, lowest first: on any
# commit, or only on those a flag such as --merged HEAD keeps.
tagged_versions() {
  local prefix=$1 tag; shift
  while IFS= read -r tag; do tag=${tag#"$prefix"}; if is_version "$tag"; then printf '%s\n' "$tag"; fi; done \
    < <(git tag "$@" --list "$prefix*") | sort -V
}
