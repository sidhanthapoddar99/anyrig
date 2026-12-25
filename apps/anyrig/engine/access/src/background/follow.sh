# Sends what the two streams of a job hold from the byte $2 and $3 on, until it has ended and all of it went.
# No byte beyond $4 and $5 goes. Nothing follows the files with `tail -f`, because that would stay behind when
# the connection breaks, and it could not say where it stands.
d=$jobs/$1
a=$2 b=$3 most_a=$4 most_b=$5 waits=$6
# Sends the next part of the file $1 from byte $2 on, up to $3, and gives the place where it stands then in $at.
part() {
  at=$2
  to=$(size "$1")
  [ "$to" -gt "$3" ] && to=$3
  [ "$to" -gt "$at" ] || return 1
  [ $((to - at)) -gt 4194304 ] && to=$((at + 4194304))
  tail -c +$((at + 1)) "$1" | head -c $((to - at)) || exit 1
  at=$to
}
[ -d "$d/begun" ] || { echo 'the job is not on the server' >&2; exit 3; }
while :; do
  over=
  [ -s "$d/ended" ] && over=1
  [ -n "$over" ] || runs "$1" || over=1
  more=
  part "$d/out" "$a" "$most_a" && more=1
  a=$at
  part "$d/err" "$b" "$most_b" >&2 && more=1
  b=$at
  [ -n "$more" ] && continue
  [ -n "$over" ] && break
  [ "$waits" = 1 ] || break
  { [ "$a" -ge "$most_a" ] && [ "$b" -ge "$most_b" ]; } && break
  sleep 1
done
