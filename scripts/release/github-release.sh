#!/usr/bin/env bash
# release/github-release.sh — create a part's git tag and its GitHub Release, once. Every release
# workflow ends with it after its publish step, so a tag exists only for a version that was published
# (the project-release skill).
#
#   bash scripts/release/github-release.sh <part> <tag prefix> <version> [--changelog <file>] [--not-latest]
#                                          [<file to attach>…]
#
# The tag is <tag prefix><version>, on the commit RELEASE_SHA names, the one the gate passed. The workflow
# gives all three: PART and TAG_PREFIX from its env, and the version its plan read. The text is the version's
# section of the changelog (notes.sh), a --- line, and the notes GitHub writes from the merged pull
# requests: its "What's Changed" list and the Full Changelog compare link. A version with no section
# gets GitHub's notes alone. The notes start at the part's previous tag, its highest one below this
# version, so the list and the link never cover another part's tags.
# A release that already exists is left as it is, and its files are not looked for, so a rerun
# changes nothing. --not-latest keeps the repository's "Latest" badge where it is, for a part that is
# not the main product, and a version lower than one the part has tagged already never takes it, so
# a late run of an older version leaves the badge on the newer one. In a repo whose release workflows
# publish several parts the root changelog is not read without --changelog, because a section headed
# 1.4.0 may be another part's; GitHub writes the notes instead. Needs gh, GH_TOKEN with contents: write, GITHUB_REPOSITORY and RELEASE_SHA.
# RELEASE_SHA is its own name because GitHub sets GITHUB_SHA itself, over any value a step gives it,
# and under workflow_run that is the newest commit, not the one the gate passed. gh uploads the files to a draft and publishes it after, so the
# release suits a repository with immutable releases turned on.
set -euo pipefail
source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/../common/_lib.sh"; cd "$CTL_ROOT"
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
source "$here/_workflows.sh"

(( $# >= 3 )) && [[ $1 != -* && -n $2 ]] && is_version "$3" \
  || die "usage: github-release.sh <part> <tag prefix> <x.y.z> [--changelog <file>] [--not-latest] [<file>…]"
part=$1 prefix=$2 version=$3; shift 3
changelog="" latest=1 files=()
while (( $# )); do case "$1" in
  --changelog) [[ -n ${2:-} ]] || die "--changelog needs a file"; changelog="$2"; shift ;;
  --not-latest) latest=0 ;;
  -*) die "unknown flag $1" ;;
  *) files+=("$1") ;;
esac; shift; done
for v in GITHUB_REPOSITORY RELEASE_SHA; do [[ -n ${!v:-} ]] || die "$v is not set; the workflow gives RELEASE_SHA the commit the gate passed"; done
[[ $RELEASE_SHA =~ ^[0-9a-f]{40}$ ]] || die "RELEASE_SHA is not a full commit: $RELEASE_SHA"
[[ -n ${GH_TOKEN:-} ]] || die "GH_TOKEN is not set; give the step GH_TOKEN: \${{ github.token }} and the job contents: write"
require_tools gh

tag=$prefix$version
newest=$(tagged_versions "$prefix" | tail -1)
# The tag just below this version: the sorted list with this version in it, up to it, without it.
previous=$( { tagged_versions "$prefix"; echo "$version"; } | sort -uV | sed "/^${version//./\\.}\$/q" | grep -vxF "$version" | tail -1 || true)
if [[ -n $newest && $newest != "$version" && $(printf '%s\n' "$version" "$newest" | sort -V | tail -1) == "$newest" ]]; then
  latest=0; warn "$part $newest is tagged already, so $version does not take the Latest badge"
fi
state=$(bash "$here/published.sh" github-release "$GITHUB_REPOSITORY" "$tag")
if [[ $state == published ]]; then ok "the release $tag already exists; nothing to do"; exit 0; fi
for f in ${files[@]+"${files[@]}"}; do [[ -f $f ]] || die "$f does not exist, so the release would ship without it"; done

notes=$(mktemp); trap 'rm -f "$notes"' EXIT
parts=$(release_workflows | while IFS= read -r f; do workflow_env "$f" PART; done | sort -u | wc -l)
if [[ -n $changelog ]] || (( parts <= 1 )); then
  bash "$here/notes.sh" "$version" ${changelog:+"$changelog"} > "$notes"
fi
args=(release create "$tag" --repo "$GITHUB_REPOSITORY" --target "$RELEASE_SHA" --title "$part $version" --generate-notes)
# gh puts the text of --notes before the notes it generates.
[[ ! -s $notes ]] || args+=(--notes "$(cat "$notes")"$'\n\n---\n')
[[ -z $previous ]] || args+=(--notes-start-tag "$prefix$previous")
(( latest )) || args+=(--latest=false)
gh "${args[@]}" ${files[@]+"${files[@]}"} >/dev/null || die "gh could not create the release $tag"
ok "released $tag on $(cut -c1-12 <<<"$RELEASE_SHA")${files[*]:+ with ${#files[@]} files}"
