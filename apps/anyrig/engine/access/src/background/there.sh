# What every look at a job needs, on the server.
#
# `ended` is written whole or not at all, by the shell that waited for the command. Without it the job runs as
# long as some process carries its name, and after that nobody knows how it ended.
jobs=${HOME:?}/.anyrig/jobs
runs() {
  p=$(cat "$jobs/$1/pid" 2>/dev/null)
  if [ -r /proc/self/stat ]; then
    [ -n "$p" ] && grep -qsF "ANYRIG_RUN=$1" "/proc/$p/environ" && return 0
    [ -n "$(grep -lsF "ANYRIG_RUN=$1" /proc/[0-9]*/environ 2>/dev/null | head -n 1)" ]
  else
    [ -n "$p" ] && kill -0 "$p" 2>/dev/null
  fi
}
size() { [ -e "$1" ] && wc -c <"$1" | tr -d ' ' || echo 0; }
state() {
  d=$jobs/$1
  [ -d "$d/begun" ] || { echo missing; return; }
  [ -s "$d/ended" ] && { echo "ended $(cat "$d/ended")"; return; }
  b=$(cat /proc/sys/kernel/random/boot_id 2>/dev/null)
  if [ -n "$b" ] && [ -s "$d/boot" ] && [ "$b" != "$(cat "$d/boot")" ]; then echo rebooted; return; fi
  runs "$1" && { echo running; return; }
  # It may have written that down since the first look.
  [ -s "$d/ended" ] && { echo "ended $(cat "$d/ended")"; return; }
  echo nobody
}
look() {
  echo "clock $(date -u +%s)"
  [ -s /run/anyrig/notice ] && echo "notice $(cat /run/anyrig/notice)"
  for i in "$@"; do
    d=$jobs/$i
    echo "job $i"
    echo "state $(state "$i")"
    [ -s "$d/pid" ] && echo "at $(cat "$d/pid") $(cat "$d/started") $(cat "$d/born" 2>/dev/null)"
    [ -s "$d/folder" ] && printf 'folder %s\n' "$(cat "$d/folder")"
    echo "size $(size "$d/out") $(size "$d/err")"
    printf 'last %s\n' "$(tail -c 2000 "$d/out" 2>/dev/null | tr '\r' '\n' | tr -d '\000' |
      sed -n '/[^[:space:]]/h
${g
p
}' | head -c 400)"
    [ -s "$d/save/log" ] && tail -n 20 "$d/save/log" | sed 's/^/save /'
    [ -s "$d/save/until" ] && echo "until $(cat "$d/save/until")"
  done
  echo end
}
