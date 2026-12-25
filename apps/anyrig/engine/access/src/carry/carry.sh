# Moves files between this machine and a bucket, with the machine's own curl. The addresses open a file for whoever
# has them, so they come in over the input and are never a word of a command, which every user here could read.
#
# Each errand is a few lines on the input: its verb, its number, a path with every odd byte written as a number, and
# what the verb needs. An address follows as lines for curl's config, up to a line with a dot.
umask 077
say() { printf 'anyrig: %s\n' "$1" >&2; }
command -v curl >/dev/null || { say 'curl is missing here'; exit 3; }
t=$(mktemp -d) || exit 1
trap 'rm -rf "$t"' EXIT
trap 'exit 1' HUP INT TERM

next() { IFS= read -r "$1" || { say 'an errand was cut off'; exit 1; }; }
# A path may end with a line break, which the shell would take away. Only one on a server can begin with ~, which is
# the user's home there.
path() {
  next "$1"
  eval "$1=\$(printf '%b.' \"\$$1\"); $1=\${$1%.}; case \$$1 in '~' | '~/'*) $1=\$HOME\${$1#?};; esac"
}
address() {
  c=
  while next l && [ "$l" != . ]; do
    c="$c$l
"
  done
}
# Without the settings of this user, and never on to another address.
ask() { printf '%s' "$c" | curl -q --config - --silent --show-error --fail --max-redirs 0 "$@"; }
bytes() { wc -c <"$1" | tr -d ' '; }
hash() { if command -v sha256sum >/dev/null; then sha256sum; else shasum -a 256; fi | cut -c 1-64; }
sum() { hash <"$1"; }
# Every file below a folder, or the one file: its size, when it was changed, and its name.
files() {
  if find "$1" -maxdepth 0 -printf '' 2>/dev/null; then
    if [ -d "$1" ]; then find "$1" -type f -printf '%s %T@ %P\0'; else find "$1" -type f -printf '%s %T@ %f\0'; fi
    return
  fi
  # On a Mac find knows no -printf, and stat has words of its own.
  if [ -d "$1" ]; then d=$1; else d=$(dirname "$1"); fi
  find "$1" -type f -exec sh -c 'd=${1%/}; shift
    for p; do s=$(stat -f "%z %Fm" "$p") || exit 1; printf "%s %s\\0" "$s" "${p#"$d"/}"; done' anyrig "$d" {} +
}

while IFS= read -r verb; do
  [ -n "$verb" ] || continue
  next n
  path f
  case $verb in
    list)
      if [ ! -e "$f" ]; then
        say "there is no such file or folder: $f"
        exit 4
      fi
      if [ -d "$f" ]; then printf 'folder\0'; else printf 'file\0'; fi
      files "$f" || exit 1
      printf 'end\0'
      ;;
    sum)
      s=$(sum "$f") && [ ${#s} = 64 ] || { say "$f cannot be read"; exit 1; }
      printf 'sum %s %s\n' "$n" "$s"
      ;;
    # A file, or so many MiB of it from a place on. The provider's mark for it is in the answer's head.
    put)
      next skip
      next many
      address
      part=$f
      if [ "$many" != all ]; then
        part=$t/part
        dd if="$f" of="$part" bs=1048576 skip="$skip" count="$many" 2>/dev/null || { say "$f cannot be read"; exit 1; }
      fi
      ask --output /dev/null --dump-header "$t/head" --upload-file "$part" || { say "sending $f failed"; exit 1; }
      m=$(tr -d '\r' <"$t/head" | sed -n 's/^[Ee][Tt][Aa][Gg]: *//p' | tail -n 1)
      printf 'put %s %s\n' "$n" "$m"
      ;;
    # A file of so many bytes. It has its name only when all of them are here.
    get)
      next many
      address
      mkdir -p "$(dirname "$f")" || exit 1
      [ ! -e "$f" ] || { say "two files have the name $f"; exit 1; }
      ask --output "$f.anyrig-part" --max-filesize "$many" || { rm -f "$f.anyrig-part"; say "fetching $f failed"; exit 1; }
      [ "$(bytes "$f.anyrig-part")" = "$many" ] || { rm -f "$f.anyrig-part"; say "$f did not come whole"; exit 1; }
      mv "$f.anyrig-part" "$f" || exit 1
      printf 'get %s %s\n' "$n" "$(sum "$f")"
      ;;
    # What the bucket holds as this file, by its hash. It is read once and kept nowhere.
    check)
      next many
      address
      rm -f "$t/broke"
      s=$({ ask --max-filesize "$many" || : >"$t/broke"; } | hash)
      [ ! -e "$t/broke" ] || { say "reading $f back failed"; exit 1; }
      printf 'check %s %s\n' "$n" "$s"
      ;;
    # A folder that holds nothing gives way to the new one. Anything else stays.
    place)
      path to
      if [ -d "$to" ] && [ ! -L "$to" ]; then rmdir "$to" 2>/dev/null; fi
      if [ -e "$to" ] || [ -L "$to" ]; then say "something is in the way: $to"; exit 5; fi
      mv "$f" "$to" || exit 1
      printf 'place %s\n' "$n"
      ;;
    drop) rm -rf "$f" ;;
    *) say 'an errand that this script does not know'; exit 2 ;;
  esac
done
printf 'done\n'
