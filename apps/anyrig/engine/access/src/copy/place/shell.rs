//! The functions of the two scripts that go along with the files of a push.

/// Functions of the check. Each line that it prints names something that is in the way, by the number of the
/// new entry.
///
/// `bent` says that something else stands where a folder should. Then no comparison may go through it.
pub(super) const CHECK: &str = r#"
soft() { [ -n "$over" ] || echo "soft $1"; }
way() { [ -n "$bent" ] || return 0
  w=${1%/*}; while [ "$w" != . ]; do [ ! -L "$w" ] && [ -d "$w" ] || return 1; w=${w%/*}; done; }
was() { while [ $# -gt 0 ]; do [ ! -L "$2" ] && [ -d "$2" ] || bent=1; shift 2; done; }
d() { while [ $# -gt 0 ]; do
    if [ -L "$2" ] || { [ -e "$2" ] && [ ! -d "$2" ]; }; then bent=1; soft "$1"
    elif [ -d "$2" ] && { [ ! -w "$2" ] || [ ! -x "$2" ]; }; then echo "closed $1"; fi
    shift 2; done; }
o() { while [ $# -gt 0 ]; do
    if [ ! -L "$2" ] && [ -d "$2" ] && way "$2"; then echo "hard $1"; fi
    shift 2; done; }
x() { while [ $# -gt 0 ]; do
    if ! way "$2"; then :
    elif [ -L "$2" ]; then soft "$1"
    elif [ -d "$2" ]; then echo "hard $1"
    elif [ ! -e "$2" ]; then :
    elif [ -L "$s/$2" ] || ! cmp -s "$2" "$s/$2"; then soft "$1"; fi
    shift 2; done; }
own() { i=$1; p=$2; shift 2; c=1
  if [ -L "$p" ] || [ ! -d "$p" ]; then
    if [ -L "$p" ] || [ -e "$p" ]; then soft "$i"; fi; return; fi
  for q; do if [ -L "$q" ] || [ -e "$q" ]; then c=$((c+1)); fi; done
  [ "$(find "$p" -exec printf '%.0sx' {} + | wc -c)" -eq "$c" ] || echo "hard $i"; }
if command -v sha256sum >/dev/null; then sums() { sha256sum "$@"; }
elif command -v shasum >/dev/null; then sums() { shasum -a 256 "$@"; }
else sums() { return 1; }; fi
as_runnable() { if [ -x "$1" ]; then [ -x "$2" ]; else [ ! -x "$2" ]; fi; }
alike() { [ -f "$1" ] && [ ! -L "$1" ] && way "$1" && as_runnable "$1" "$s/$1"; }
all_same() {
  for q; do alike "$q" || return 1; done
  sums "$@" >"$n/sums" 2>/dev/null && (cd -- "$s" && sums "$@") >"$n/new-sums" 2>/dev/null &&
    cmp -s "$n/sums" "$n/new-sums"; }
b() { if all_same "$@"; then (cd -- "$s" && rm -f -- "$@") || exit 1; return; fi
  c=$#
  while [ $c -gt 0 ]; do c=$((c-1))
    if alike "$1"; then set -- "$@" "$1" "$s/$1"; fi
    shift; done
  [ $# -gt 0 ] || return 0
  c=$#; is_known=; ! sums "$@" >"$n/sums" 2>/dev/null || is_known=1
  exec 4<"$n/sums"
  while [ $c -gt 0 ]; do c=$((c-2)); y=1; z=2
    if [ -z "$is_known" ]; then ! cmp -s "$1" "$2" || z=1
    else read -r y _ <&4; read -r z _ <&4; y=${y#\\}; z=${z#\\}; fi
    if [ -n "$y" ] && [ "$y" = "$z" ]; then set -- "$@" "$2"; fi
    shift 2; done
  [ $# -eq 0 ] || rm -f "$@" || exit 1; }
"#;

/// Functions of the step that moves the files. Each one does only what is still to do, because the step may
/// have stopped anywhere before.
pub(super) const RUN: &str = r#"
fail() { echo stuck; echo "$1" >&2; exit 1; }
real() { for q; do [ ! -L "$q" ] && [ -d "$q" ] || return 1; done; }
g() { c=$#
  while [ $c -gt 0 ]; do c=$((c-1))
    if [ -L "$1" ] || { [ -e "$1" ] && [ ! -d "$1" ]; }; then set -- "$@" "$1"; fi
    shift; done
  [ $# -eq 0 ] || rm -f "$@" || fail 'a file that is gone here could not be removed'; }
e() { rmdir "$@" 2>/dev/null; :; }
d() { c=$#
  while [ $c -gt 0 ]; do c=$((c-1))
    if [ -L "$1" ] || [ ! -d "$1" ]; then
      if [ -L "$1" ] || [ -e "$1" ]; then rm -f "$1" || fail 'a file could not make room for a folder'; fi
      set -- "$@" "$1"; fi
    shift; done
  [ $# -eq 0 ] || mkdir "$@" || fail 'a folder could not be made'; }
v() { to=$1; shift; c=$#
  while [ $c -gt 0 ]; do c=$((c-1))
    if [ -L "$s/$to$1" ] || [ -e "$s/$to$1" ]; then set -- "$@" "$s/$to$1"; fi
    shift; done
  [ $# -gt 0 ] || return 0
  [ -z "$new_times" ] || touch "$@" || fail 'a file could not get its time'
  mv -f "$@" "$to" || fail 'a file could not be moved into its place'; }
l() { times=$new_times; new_times=; v "$@"; new_times=$times; }
"#;

/// The end of the step that moves the files.
pub(super) const DONE: &str = r#"
node "$t" >"$m/node" || fail 'the list of the copy could not be written'
if [ -f "$n/last" ]; then mv -f -- "$n/last" "$m/last" || fail 'the list of the copy could not be written'; fi
mv -- "$n" "$m/old-$id" || fail 'the list of the copy could not be written'
echo placed
cd /; rm -rf -- "$m/old-$id"
"#;
