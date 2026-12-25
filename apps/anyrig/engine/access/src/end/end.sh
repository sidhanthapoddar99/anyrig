# The end of a rented server, on the server itself. It runs as root in any plain sh, as
#   sh -c <this text> anyrig <what> <words…>
#
# The end is one systemd timer in /etc, so a reboot keeps it, for one moment, so nothing can stretch it. Its
# name carries that moment in seconds. A later end is a second timer beside the first, and the first one
# goes only when systemd holds the second. So the server has an end at every moment, and with two of them
# the earlier one holds.
d=/etc/systemd/system
say() { printf 'anyrig: %s\n' "$1" >&2; }

# Ends the server now, by the ways that are left. The later ones are for a systemd that does not answer.
off() {
  trap '' EXIT
  say 'this server has no end that is certain, so it is turned off'
  systemctl --no-block poweroff || systemctl poweroff -ff || poweroff -f
  sleep 120
  systemctl poweroff -ff
  exit 1
}

# What comes in becomes this unit file whole, or not at all.
put() {
  cat >"$d/.$1.new" && chmod 644 "$d/.$1.new" && mv -f "$d/.$1.new" "$d/$1"
}

# The moments of all timers, one on a line.
timers() {
  for f in "$d"/anyrig-end-*.timer; do
    [ -e "$f" ] || continue
    f=${f##*/anyrig-end-}
    printf '%s\n' "${f%.timer}"
  done
}

# Whether systemd holds the timer for the moment $1, which is $2 in words, and waits for it.
holds() {
  shown=$(systemctl show "anyrig-end-$1.timer") || return 1
  for line in LoadState=loaded UnitFileState=enabled ActiveState=active SubState=waiting \
    "FragmentPath=$d/anyrig-end-$1.timer" NeedDaemonReload=no Unit=anyrig-end.service; do
    printf '%s\n' "$shown" | grep -qxF -- "$line" || { say "the timer lacks $line"; return 1; }
  done
  printf '%s\n' "$shown" | grep -qF -- "OnCalendar=$2 UTC ;" || { say 'the timer has another time'; return 1; }
}

# Sets a timer for the moment $1, which is $2 in words, beside whatever is there.
#
# Neither unit waits for the rest of the boot, because the first boot sets them while the rest waits for it.
set_timer() {
  put anyrig-end.service <<'UNIT' || return 1
[Unit]
Description=anyrig: the time of this server is up
DefaultDependencies=no

[Service]
Type=oneshot
ExecStart=/usr/bin/systemctl --no-block poweroff
UNIT
  put "anyrig-end-$1.timer" <<UNIT || return 1
[Unit]
Description=anyrig: this server ends at $2 UTC
DefaultDependencies=no
Conflicts=shutdown.target
Before=shutdown.target

[Timer]
OnCalendar=$2 UTC
AccuracySec=1s
Persistent=true
Unit=anyrig-end.service

[Install]
WantedBy=timers.target
UNIT
  sync
  systemctl daemon-reload && systemctl enable "anyrig-end-$1.timer" &&
    systemctl start "anyrig-end-$1.timer" && holds "$1" "$2"
}

# Takes every timer away but the one for the moment $1.
only() {
  [ -e "$d/anyrig-end-$1.timer" ] || return 1
  for one in $(timers); do
    [ "$one" = "$1" ] && continue
    systemctl disable --now "anyrig-end-$one.timer" && rm -f "$d/anyrig-end-$one.timer" || return 1
  done
  rm -f "$d"/.anyrig-end*.new
  sync
  systemctl daemon-reload
}

# These properties of a unit, each on a line, as systemd itself holds them. `systemctl show` prints a time in
# another form at each version, and this one never does.
properties() {
  # shellcheck disable=SC2086 # The names in $3 are one word each.
  busctl get-property org.freedesktop.systemd1 "/org/freedesktop/systemd1/unit/$1" \
    "org.freedesktop.systemd1.$2" $3 || printf 'unreadable\n'
}

look() {
  about='LoadState FragmentPath DropInPaths NeedDaemonReload Conditions Asserts'
  printf 'clock %s\n' "$(date -u +%s)"
  printf 'service\n'
  properties anyrig_2dend_2eservice Unit "$about"
  properties anyrig_2dend_2eservice Service ExecStart
  for one in $(timers); do
    printf 'timer %s\n' "$one"
    properties "anyrig_2dend_2d${one}_2etimer" Unit "$about UnitFileState ActiveState SubState"
    properties "anyrig_2dend_2d${one}_2etimer" Timer \
      'Unit TimersMonotonic RandomizedDelayUSec TimersCalendar NextElapseUSecRealtime'
  done
  printf 'end\n'
}

# The boot of server $1, whose first end is the moment $2, which is $3 in words. Every boot comes here.
boot() {
  trap off EXIT
  trap 'exit 1' HUP INT TERM
  umask 022
  is=/etc/anyrig/server
  if [ -e "$is" ] && [ "$(cat "$is")" = "$1" ]; then
    # The end may have been moved since the first boot, so what stands here counts.
    now=$(date -u +%s) && [ -n "$(timers)" ] || exit 1
    for one in $(timers); do
      [ "$one" -gt "$now" ] || exit 1
    done
  else
    set_timer "$2" "$3" && only "$2" || exit 1
    mkdir -p /etc/anyrig && printf '%s\n' "$1" >"$is.new" && mv -f "$is.new" "$is" && sync || exit 1
  fi
  trap - EXIT HUP INT TERM
}

what=$1
shift
case $what in
  boot) boot "$@" ;;
  look) look ;;
  move) set_timer "$1" "$2" && only "$1" ;;
  only) only "$1" ;;
  *) exit 2 ;;
esac
