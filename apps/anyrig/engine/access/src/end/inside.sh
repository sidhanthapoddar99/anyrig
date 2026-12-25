# Reads and moves the end of a rented container, over ssh and as root, as
#   sh -c <this text> anyrig <what> <words…>
# The first process of the container goes by the one moment in the file, and says in another one what it goes
# by. That process is found by the server's ID, which stands in the words that it was started with.
d=/etc/anyrig r=/run/anyrig

look() {
  # A new end counts once the first process has read it, which it does every few seconds. A call to the
  # provider can hold it up for half a minute.
  i=0
  while [ "$i" -lt 45 ]; do
    read -r pid beat holds tested <"$r/timer" || pid=
    [ "$holds" = "$(cat "$d/end")" ] && break
    i=$((i + 1))
    sleep 1
  done
  printf 'clock %s\n' "$(date -u +%s)"
  printf 'server %s\n' "$(cat "$d/server")"
  printf 'end %s\n' "$(cat "$d/end")"
  case $pid in
    '' | *[!0-9]*) printf 'timer none\n' ;;
    *)
      if tr '\000' ' ' <"/proc/$pid/cmdline" | grep -qF -- "set -- '$1' "; then
        printf 'timer %s %s %s\n' "$beat" "$holds" "$tested"
      else
        printf 'timer none\n'
      fi
      ;;
  esac
  printf 'done\n'
}

# The file is the old one or the new one, and never none.
move() {
  [ "$(cat "$d/server")" = "$1" ] || { echo 'it is another server' >&2; return 1; }
  printf '%s\n' "$2" >"$d/end.new" && sync && mv -f "$d/end.new" "$d/end" && sync
}

what=$1
shift
case $what in
  look) look "$@" ;;
  move) move "$@" ;;
  *) exit 2 ;;
esac
