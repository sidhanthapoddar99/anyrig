#!/usr/bin/env bash
# release/plan.sh — what a release workflow's run builds, and whether it publishes.
#
#   bash scripts/release/plan.sh <tag prefix> <version> <kind> [<name>]
#
# The workflow reads <version> from the part's own manifest and gives its TAG_PREFIX. <kind> and <name>
# are published.sh's: npm, crate, pypi or image with the registry's name for the part, or github-release
# for a part whose GitHub Release is the publish (files, desktop), with owner/repo, which defaults to
# GITHUB_REPOSITORY. It prints key=value lines for $GITHUB_OUTPUT:
#
#   sha       the commit to build: the commit the version's tag names when the tag exists (a version
#             released before, or a Go module's, whose tag is its version), else HEAD, so a version's
#             files come from one commit
#   version   the version it was given
#   tag       the version's tag name, <tag prefix><version>
#   state     new          publish it
#             published    the registry has it; the release job finishes the tag and the GitHub Release
#             superseded   a higher version of the part is tagged already, so this one is never
#                          published: a release never goes back, and npm refuses to
#
# Every job that publishes runs it again before it publishes, because "Re-run failed jobs" keeps the
# plan job's old answer, and a run re-run hours later must act on what is true then. It writes nothing.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
source "$here/_workflows.sh"
die() { printf 'plan: %s\n' "$*" >&2; exit 1; }
(( $# >= 3 && $# <= 4 )) || die "usage: plan.sh <tag prefix> <version> <npm|crate|pypi|image|github-release> [<name>]"
prefix=$1 version=$2 kind=$3 name=${4:-}
[[ -n $prefix ]] || die "no tag prefix; set TAG_PREFIX in the workflow's env"
is_version "$version" || die "'$version' is not x.y.z; the workflow reads it from the part's manifest"

tag=$prefix$version
newest=$(tagged_versions "$prefix" | tail -1)
sha=$(git rev-parse HEAD)
if tagged=$(git rev-parse -q --verify "refs/tags/$tag^{commit}"); then sha=$tagged; fi

if [[ -n $newest && $newest != "$version" && $(printf '%s\n' "$version" "$newest" | sort -V | tail -1) == "$newest" ]]; then
  state=superseded
else
  case $kind in
    github-release) state=$(bash "$here/published.sh" github-release "${name:-${GITHUB_REPOSITORY:?set GITHUB_REPOSITORY or name owner/repo}}" "$tag") ;;
    npm|crate|pypi|image) [[ -n $name ]] || die "$kind needs the part's name in the registry"
      state=$(bash "$here/published.sh" "$kind" "$name" "$version") ;;
    *) die "unknown kind $kind; one of: npm crate pypi image github-release" ;;
  esac
fi

printf 'sha=%s\nversion=%s\ntag=%s\nstate=%s\n' "$sha" "$version" "$tag" "$state"
case $state in
  superseded) printf 'plan: %s is superseded: %s is tagged already, so this version is skipped\n' "$tag" "$newest" >&2 ;;
  *) printf 'plan: %s is %s; build from %s\n' "$tag" "$state" "${sha:0:12}" >&2 ;;
esac
