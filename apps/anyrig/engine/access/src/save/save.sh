# Saves the work of a job into a bucket, puts it back, and sends the results. It runs on the server as
#   sh save.sh <the folder of the job> <what>
# beside the job, as the same user, and needs no systemd, because a rented container has none.
#
# No login is on the server. Each `l-…` file holds one signed address that writes one object, and each `g-…`
# one that reads one. They are given to curl as a file, never as a word that every program could see.
#
# A save goes to one of two places, and never to the one that holds the last whole save. It first takes the mark
# of its place away and writes the mark again last. So one whole save is there at every moment.
#
# A file `busy-…` with the number of its process stands beside the addresses while something of a save may be on
# its way. One whose process is gone counts for nothing.
umask 077
LC_ALL=C
export LC_ALL
j=$1
what=$2
s=$j/save
saves=0 results=0 off=0 every=600 end=0 most=0 piece=268435456
# Only numbers stand in it.
. "$s/plan" || exit 1
now() { date -u +%s; }
bytes() { wc -c <"$1" | tr -d ' '; }
sha() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d ' ' -f 1
}
# Asks with curl's own words behind $1, puts the answer into the file $1, and prints the status. curl prints 000
# when nobody answered.
ask() {
  to=$1
  shift
  curl -q -sS -o "$to" -w '%{http_code}' --connect-timeout 20 --speed-limit 1 --speed-time 60 "$@" 2>/dev/null
}
# Sends the file $2 to the address $1.
put() {
  [ -s "$s/l-$1" ] || return 1
  for t in 1 2 3; do
    case $(ask /dev/null -K "$s/l-$1" -T "$2") in 2??) return 0 ;; esac
    sleep $((t * 2))
  done
  return 1
}
# Brings the object of the address $1 into the file $2. 1 says that there is none. 2 says that nobody answered,
# and 3 that the bucket does not let us read it. In both cases it may be there.
get() {
  [ -s "$s/g-$1" ] || return 1
  no=2
  for t in 1 2 3; do
    case $(ask "$2" -K "$s/g-$1") in
      2??) return 0 ;;
      404) return 1 ;;
      403) no=3 ;;
      *) no=2 ;;
    esac
    sleep $((t * 2))
  done
  return $no
}
# Writes down how the save $1 went. `at` is the time that it stands there with.
note() {
  at=$(now)
  printf '%s %s %s %s %s\n' "$1" "$2" "$at" "$3" "$4" >>"$s/log"
}
# Writes the names of all files below the paths of the file $1 into $s/list, without those that may hold secrets.
list() {
  nl='
'
  empty=
  find . -maxdepth 0 -empty >/dev/null 2>&1 && empty='-o -type d -empty'
  while IFS= read -r p; do
    # Only the results may name a path outside of the job's folder. A name with a dash in front is no option.
    case $p in
      . | /*) ;;
      '~/'*) p=$HOME/${p#??} ;;
      *) p=./$p ;;
    esac
    [ -e "$p" ] || [ -L "$p" ] || continue
    # shellcheck disable=SC2086 # The words of $empty are options.
    find "$p" ! -path "*$nl*" \( -type f -o -type l $empty \) -print 2>/dev/null
  done <"$1" | awk -f "$s/names.awk" -v out="$s/left-out" >"$s/list"
}
# Cuts what comes in into pieces and sends each to the place $1. One piece at a time lies on the disk.
send() {
  i=0 all=0
  : >"$s/pieces"
  while :; do
    dd of="$s/piece" bs=1048576 count=$((piece / 1048576)) iflag=fullblock 2>/dev/null ||
      { echo 'the disk is full' >"$s/why"; return 1; }
    n=$(bytes "$s/piece")
    [ "$n" -gt 0 ] || break
    all=$((all + n)) i=$((i + 1))
    name=$1-$(printf '%04d' "$i")
    if [ "$all" -gt "$most" ] || [ ! -s "$s/l-$name" ]; then echo 'it is larger than --save-most' >"$s/why"; return 1; fi
    h=$(sha "$s/piece")
    put "$name" "$s/piece" || { echo 'a piece did not arrive in the bucket' >"$s/why"; return 1; }
    printf 'piece %s %s\n' "$h" "$n" >>"$s/pieces"
    [ "$n" -lt "$piece" ] && break
  done
  rm -f "$s/piece"
  echo "$all" >"$s/all"
}
# Sends what `tar` prints for the words behind $2 to the place $1, as the save $2.
save() {
  p=$1 n=$2
  shift 2
  rm -f "$s/why" "$s/tar" "$s/all"
  printf 'anyrig-save 1\nbegun %s\n' "$n" >"$s/mark"
  put "$p-whole" "$s/mark" || { note "$n" "$p" 0 'the bucket cannot be reached'; return 1; }
  { tar -cf - "$@" 2>/dev/null; echo $? >"$s/tar"; } | send "$p"
  if [ $? != 0 ] || [ ! -s "$s/all" ]; then
    rm -f "$s/piece"
    note "$n" "$p" 0 "$(cat "$s/why" 2>/dev/null || echo 'it broke off')"
    return 1
  fi
  # 1 says that a file changed while it was read. Programs that save their state in one step are not hurt by it.
  case $(cat "$s/tar") in
    0) state=whole ;;
    1) state=changed ;;
    *) note "$n" "$p" 0 'a file could not be read'; return 1 ;;
  esac
  {
    printf 'anyrig-save 1\nnumber %s\nmade %s\nbytes %s\nstate %s\n' "$n" "$(now)" "$(cat "$s/all")" "$state"
    cat "$s/pieces"
    echo end
  } >"$s/mark"
  put "$p-whole" "$s/mark" || { note "$n" "$p" 0 'its mark did not arrive in the bucket'; return 1; }
  note "$n" "$p" "$(cat "$s/all")" "$state"
}
work() {
  [ "$saves" = 1 ] || return 0
  : >"$s/busy-$$"
  save_now
  c=$?
  rm -f "$s/busy-$$"
  return $c
}
save_now() {
  cd "$(cat "$j/folder")" || return 1
  n=$(($(cat "$s/number" 2>/dev/null || echo 0) + 1))
  echo "$n" >"$s/number"
  if [ "$(cat "$s/whole-at" 2>/dev/null)" = a ]; then p=b; else p=a; fi
  list "$s/paths"
  save "$p" "$n" -T "$s/list" && echo "$p" >"$s/whole-at"
}
# Says in the bucket that the job has ended, for the case that the server is gone before anybody looks. The shell
# beside the job runs it, because the loop may be in the middle of a save.
tell_end() {
  : >"$s/busy-$$"
  tries=0
  while [ -s "$s/l-ended" ] && [ "$tries" -lt 60 ]; do
    put ended "$j/ended" && break
    tries=$((tries + 1))
    sleep 60
  done
  rm -f "$s/busy-$$"
}
# The output of the job, how it ended, and the files that were to come back.
send_results() {
  cd "$(cat "$j/folder")" || return 1
  rm -rf "$s/own" && mkdir -p "$s/own/anyrig-output" || return 1
  for f in out err ended; do ln "$j/$f" "$s/own/anyrig-output/$f" || cp "$j/$f" "$s/own/anyrig-output/$f" || return 1; done
  list "$s/wanted"
  here=$(pwd -P)
  save r 1 -C "$s/own" anyrig-output -C "$here" -T "$s/list"
}
turn_off() {
  sync
  for r in 'sudo -n' ''; do
    $r systemctl poweroff && return 0
  done 2>/dev/null
}
# Saves again and again while the job runs. The pause before a save counts from a time that is written down, first when
# the job began and then when the last save was noted. This loop comes to its next line later than that on a busy server,
# and what the clock did meanwhile would be missed.
loop() {
  at=$(cat "$j/started" 2>/dev/null)
  next=$((${at:-$(now)} + every)) warned='' last=0
  keeper=$(cat "$j/pid")
  while [ ! -s "$j/ended" ] && [ -d "/proc/$keeper" ]; do
    . "$s/plan"
    t=$(now)
    # The clock was put back, as on a new server that had a wrong one. That time is no pause.
    [ "$next" -gt $((t + every)) ] && next=$((t + every))
    if [ -z "$warned" ] && [ -s /run/anyrig/notice ]; then
      warned=1
      work
    elif [ "$end" -gt 0 ] && [ "$last" != "$end" ] && [ "$t" -ge $((end - 300)) ]; then
      last=$end
      work
    elif [ "$t" -ge "$next" ]; then
      at=$t
      work
      next=$((at + every))
    fi
    sleep 2
  done
  sleep 1
  . "$s/plan"
  if [ "$results" = 1 ] && [ -s "$j/ended" ]; then
    for t in 1 2 3 4 5; do
      send_results && { [ "$off" = 1 ] && turn_off; return; }
      sleep $((t * 20))
    done
  fi
}
# Goes into the job's folder, and makes it when nothing has made it yet on this server.
enter() {
  case $1 in
    '~') set -- "$HOME" ;;
    '~/'*) set -- "$HOME/${1#??}" ;;
  esac
  mkdir -p "$1" && cd "$1"
}
# Puts what lies in $s/back into the job's folder $1. What was saved takes the place of what stands there.
merge() {
  enter "$1" || return 1
  while IFS= read -r p; do
    [ -e "$s/back/$p" ] || [ -L "$s/back/$p" ] || continue
    if [ "$p" = . ]; then
      cp -a "$s/back/." . || return 1
      continue
    fi
    rm -rf "./$p" && mkdir -p "./$(dirname "$p")" && mv "$s/back/$p" "./$p" || return 1
  done <"$s/paths"
  rm -rf "$s/back"
}
# Unpacks the save at the place $1 into $s/back, and only when every piece is the one that was sent.
unpack() {
  rm -rf "$s/back" "$s/bad" && mkdir "$s/back" || return 1
  i=0
  while read -r w h _; do
    [ "$w" = piece ] || continue
    i=$((i + 1))
    if get "$1-$(printf '%04d' "$i")" "$s/piece" && [ "$(sha "$s/piece")" = "$h" ]; then
      cat "$s/piece"
      rm -f "$s/piece"
    else
      : >"$s/bad"
      break
    fi
  done <"$s/mark-$1" | tar -xf - -C "$s/back" 2>/dev/null || return 1
  [ ! -e "$s/bad" ]
}
# Puts the newest whole save back into the folder $1, or the one before it, and says which number it had.
restore() {
  (enter "$1") || { echo failed; return; }
  a=0 b=0
  for p in a b; do
    get "$p-whole" "$s/mark-$p"
    case $? in
      1) continue ;;
      2) echo unreachable; return ;;
      3) echo refused; return ;;
    esac
    [ "$(head -n 1 "$s/mark-$p")" = 'anyrig-save 1' ] && [ "$(tail -n 1 "$s/mark-$p")" = end ] || continue
    n=$(sed -n 's/^number \([0-9][0-9]*\)$/\1/p' "$s/mark-$p")
    [ $p = a ] && a=${n:-0} || b=${n:-0}
  done
  order='a b'
  [ "$b" -gt "$a" ] && order='b a'
  for p in $order; do
    [ $p = a ] && n=$a || n=$b
    [ "$n" -gt 0 ] || continue
    if unpack "$p"; then
      merge "$1" || { echo failed; return; }
      # Numbers only ever go up, also past a save that was refused here.
      [ "$a" -gt "$b" ] && echo "$a" >"$s/number" || echo "$b" >"$s/number"
      echo "$p" >"$s/whole-at"
      echo "restored $n"
      return
    fi
  done
  [ "$a$b" = 00 ] && echo 'restored 0' || echo broken
}
case $what in
  loop) loop ;;
  now) work ;;
  ended) tell_end ;;
  restore) restore "$3" ;;
  merge) merge "$3" && echo "restored $4" || echo failed ;;
  *) exit 2 ;;
esac
