#!/bin/sh
# Installs anyrig from its GitHub Releases, or brings it to another version. It needs no admin rights.
#
#   curl -fsSL https://raw.githubusercontent.com/sidhanthapoddar99/anyrig/main/install.sh | sh
#   curl -fsSL …/install.sh | sh -s -- --version 0.1.0 --dir ~/bin
#
# It picks the file for this system from the newest release that has one, or from the version named,
# checks it against that release's SHA256SUMS, starts it once, and only then puts it in place with one
# rename. So a failed download or a wrong file leaves an installed anyrig as it was, and a second run of
# the same version changes nothing.
#
# The release workflow names the files anyrig-<version>-<os>-<arch>.tar.gz, and `anyrig update` looks for
# the same names, so the three change together. POSIX sh only, so it runs under dash and macOS's sh.
set -eu

REPO=sidhanthapoddar99/anyrig
BIN=anyrig
PAGE=https://github.com/$REPO/releases

usage() {
  cat <<H
Installs anyrig, or brings it to another version.

Usage: install.sh [--version X.Y.Z] [--dir FOLDER]

  --version X.Y.Z  install this version and stay at it. \`anyrig update --unpin\` lets it move again
                   (default: the newest release; INSTALL_VERSION sets it too)
  --dir FOLDER     the folder for the program  (default: ~/.local/bin; INSTALL_DIR sets it too)
  -h, --help       show this help

ANYRIG_RELEASES names a folder or a server laid out as the releases, in place of GitHub: list.json, the
list GitHub's API gives, and download/v<version>/ with the files.
Systems: Linux and macOS, each on Intel or AMD and on ARM.
H
}

say() { printf '%s\n' "$*"; }
die() { printf 'anyrig install: %s\n' "$*" >&2; exit 1; }

fetch() { # <url> <file>
  if command -v curl >/dev/null 2>&1; then curl -fsSL --retry 3 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then wget -q -O "$2" "$1"
  else die "needs curl or wget"; fi
}

# The list of releases, newest first. A token lets a shared address, such as an office, ask more often. It
# goes to GitHub's API alone, on stdin, because every process can read another's arguments.
fetch_list() { # <file>
  if [ -z "$place" ] && [ -n "${GITHUB_TOKEN:-}" ] && command -v curl >/dev/null 2>&1; then
    printf 'header = "Authorization: Bearer %s"\n' "$GITHUB_TOKEN" | curl -fsSL --retry 3 -K - -o "$1" "$list"
  else fetch "$list" "$1"; fi
}

sum_of() { # <file>
  if command -v sha256sum >/dev/null 2>&1; then sha256sum < "$1" | cut -d ' ' -f 1
  elif command -v shasum >/dev/null 2>&1; then shasum -a 256 < "$1" | cut -d ' ' -f 1
  else die "neither sha256sum nor shasum is here, so the download cannot be checked"; fi
}

# Sets os and arch to the words the release's files carry.
this_system() {
  os=$(uname -s) arch=$(uname -m)
  # A terminal under Rosetta on an Apple Silicon Mac names the emulated processor.
  if [ "$os" = Darwin ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)" = 1 ]; then arch=arm64; fi
  case $os in
    Linux) os=linux ;;
    Darwin) os=darwin ;;
    *) die "there is no build for $os yet; see $PAGE" ;;
  esac
  case $arch in
    x86_64|amd64) arch=amd64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) die "there is no build for the processor $arch; see $PAGE" ;;
  esac
}

# Prints the newest version that has a file for this system. The list is one JSON text; every comma
# starts a new line, so each key stands on a line of its own. A quote inside a string has a backslash
# before it, so release notes never look like a key. [ \t] and not [[:space:]], because mawk 1.3.3
# (Debian 10, Ubuntu 18.04) has no character classes.
newest() {
  fetch_list "$work/list" ||
    die "could not read the releases at $list. Without GITHUB_TOKEN, GitHub allows 60 requests an hour"
  tr ',' '\n' < "$work/list" | awk '
    /"tag_name"[ \t]*:/ { skip = 0 }
    /"(draft|prerelease)"[ \t]*:[ \t]*true/ { skip = 1 }
    /"browser_download_url"[ \t]*:/ && !skip { sub(/.*\//, ""); sub(/".*/, ""); print }' |
    sed -n "s/^$BIN-\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)-$os-$arch\.tar\.gz\$/\1/p" |
    sort -t . -k 1,1nr -k 2,2nr -k 3,3nr | head -n 1
}

# What the program in place says it is, or nothing. A home of its own keeps a try away from the real one.
version_in_place() {
  [ -x "$dir/$BIN" ] || return 0
  ANYRIG_HOME="$work/home" "$dir/$BIN" --version 2>/dev/null | sed -n "s/^$BIN //p" || true
}

place_it() {
  base=$releases/download/v$version file=$BIN-$version-$os-$arch.tar.gz
  fetch "$base/SHA256SUMS" "$work/SHA256SUMS" || die "there is no release $version with a SHA256SUMS at $base"
  want=$(awk -v name="$file" '$2 == name || $2 == "*" name { print $1; exit }' "$work/SHA256SUMS")
  [ -n "$want" ] || die "anyrig $version has no file for this system ($file)"
  say "Downloading anyrig $version for $os $arch"
  fetch "$base/$file" "$work/$file" || die "could not download $base/$file"
  have=$(sum_of "$work/$file")
  [ "$have" = "$want" ] || die "$file does not match its checksum: it is $have, not $want. Nothing was installed"
  tar -xzf "$work/$file" -C "$work" "$BIN" || die "could not unpack $file"

  mkdir -p "$dir" || die "could not make the folder $dir; name another with --dir"
  # Beside its place, so the last step is one rename and never a half-written program.
  new=$dir/.$BIN-install-$$
  cp "$work/$BIN" "$new" || die "could not write to $dir; name another folder with --dir"
  chmod 755 "$new"
  said=$(ANYRIG_HOME="$work/home" "$new" --version 2>&1) || die "the program does not start here: $said"
  [ "$said" = "$BIN $version" ] || die "the release holds '$said', not $BIN $version. Nothing was installed"
  mv -f "$new" "$dir/$BIN" || die "could not replace $dir/$BIN"
  new=''
  say "Installed anyrig $version in $dir"
}

# The programs a person may still want. Each is needed only for its own provider, so none is installed.
name_tools() {
  missing=''
  for tool in 'ssh:your own servers' 'aws:AWS' 'gcloud:Google Cloud' 'az:Azure' 'vastai:Vast.ai' 'akash:Akash'; do
    command -v "${tool%%:*}" >/dev/null 2>&1 || missing="$missing
  ${tool%%:*}  for ${tool#*:}"
  done
  [ -z "$missing" ] || say "Not on this computer. You need one only if you use that provider:$missing"
}

main() {
  version=${INSTALL_VERSION:-} dir=${INSTALL_DIR:-}
  while [ $# -gt 0 ]; do
    case $1 in
      --version) version=${2:?--version needs a version}; shift 2 ;;
      --dir) dir=${2:?--dir needs a folder}; shift 2 ;;
      -h|--help) usage; exit 0 ;;
      *) usage >&2; die "unknown option $1" ;;
    esac
  done
  [ -n "$dir" ] || dir=${HOME:?HOME is not set, so give a folder with --dir}/.local/bin
  version=${version#v} pin=$version
  if [ -n "$version" ]; then
    printf '%s\n' "$version" | grep -qxE '[0-9]+\.[0-9]+\.[0-9]+' || die "'$version' is not a version such as 0.1.0"
  fi

  place=${ANYRIG_RELEASES:-}
  place=${place%/}
  case $place in ''|*://*) ;; *) place=file://$place ;; esac
  releases=${place:-$PAGE}
  if [ -n "$place" ]; then list=$place/list.json
  else list="https://api.github.com/repos/$REPO/releases?per_page=100"; fi

  this_system
  work=$(mktemp -d) new=''
  trap 'rm -rf "$work"; [ -z "$new" ] || rm -f "$new"' EXIT
  trap 'exit 130' INT TERM HUP

  [ -n "$version" ] || version=$(newest)
  [ -n "$version" ] || die "no release of anyrig has a file for $os $arch; see $PAGE"
  if [ "$(version_in_place)" = "$version" ]; then say "anyrig $version is already in $dir. Nothing changed"
  else place_it; fi
  if [ -n "$pin" ]; then
    "$dir/$BIN" update --pin "$pin" >/dev/null ||
      die "anyrig $pin is installed, but not pinned, so \`anyrig update\` would move it"
    say "It stays at $pin until you run: anyrig update --unpin"
  fi

  found=$(command -v "$BIN" 2>/dev/null || true)
  case $found in
    "$dir/$BIN") ;;
    '') say "Add $dir to your PATH to start it by its name." ;;
    *) say "Your PATH finds another anyrig first: $found" ;;
  esac
  name_tools
}

# The last line starts it, so a download that breaks off runs nothing.
main "$@"
