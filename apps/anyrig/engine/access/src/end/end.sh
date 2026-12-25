# The end of a rented server, on the server itself. It runs as root in any plain sh, as
#   sh -c <this text> anyrig <what> <words…>
#
# The end is one systemd timer in /etc, so a reboot keeps it, for one moment, so nothing can stretch it. Its
# name carries that moment in seconds. A later end is a second timer beside the first, and the first one
# goes only when systemd holds the second. So the server has an end at every moment, and with two of them
# the earlier one holds.
d=/etc/systemd/system
# Where the end stands for the moment of a copy. It is no part of the disk.
r=/run/systemd/system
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

# Takes the end away that stands in the place for a copy.
drop_hidden() {
  for f in "$r"/anyrig-copy-end-*.timer; do
    [ -e "$f" ] || continue
    systemctl stop "${f##*/}" && rm -f "$f" || return 1
  done
  rm -f "$r/anyrig-copy-end.service"
}

# Takes every timer away but the one for the moment $1. An anyrig that was killed during a copy leaves one in the
# place for it, and that one would still turn the server off at the end from before.
only() {
  [ -e "$d/anyrig-end-$1.timer" ] || return 1
  for one in $(timers); do
    [ "$one" = "$1" ] && continue
    systemctl disable --now "anyrig-end-$one.timer" && rm -f "$d/anyrig-end-$one.timer" || return 1
  done
  drop_hidden || return 1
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

# A disk that came from another server still holds the keys that opened that one. They go before cloud-init writes the
# new key. The homes come from the list of users. Only root does it, so nobody who tries this script on their own
# computer loses a key.
forget_keys() {
  [ "$(id -u)" = 0 ] && [ -r /etc/passwd ] || return 0
  cut -d : -f 6 /etc/passwd | sort -u | while IFS= read -r home; do
    case $home in /?*) rm -f "$home/.ssh/authorized_keys" "$home/.ssh/authorized_keys2" ;; esac
  done
}

# The first boot of server $1 from the copy of a disk, where the provider itself ends the server.
fresh() {
  is=/etc/anyrig/server
  [ -e "$is" ] && [ "$(cat "$is")" = "$1" ] && return 0
  forget_keys
  mkdir -p /etc/anyrig && printf '%s\n' "$1" >"$is"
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
    forget_keys
    mkdir -p /etc/anyrig && printf '%s\n' "$1" >"$is.new" && mv -f "$is.new" "$is" && sync || exit 1
  fi
  trap - EXIT HUP INT TERM
}

# A copy of this disk would hold the timer too, and a new server from it would find the timer past its time at its
# first boot and turn itself off. So for the moment of a copy the end stands in a place that is no part of the disk.
# A reboot meanwhile loses that place, and then `boot` finds no timer and turns the server off, which is the safe
# side. It has a name of its own, because systemd takes the file in /etc when both have one.

# Whether systemd holds the timer for the moment $1, which is $2 in words, in the place for a copy.
holds_there() {
  shown=$(systemctl show "anyrig-copy-end-$1.timer") || return 1
  for line in LoadState=loaded ActiveState=active SubState=waiting \
    "FragmentPath=$r/anyrig-copy-end-$1.timer" NeedDaemonReload=no Unit=anyrig-copy-end.service; do
    printf '%s\n' "$shown" | grep -qxF -- "$line" || { say "the timer for the copy lacks $line"; return 1; }
  done
  printf '%s\n' "$shown" | grep -qF -- "OnCalendar=$2 UTC ;" || { say 'the timer for the copy has another time'; return 1; }
}

# Moves the end, which is the moment $1 and $2 in words, out of the disk. The timer in /etc goes only when systemd
# holds the other one.
hide() {
  [ "$(timers)" = "$1" ] || { say 'the server holds another end'; return 1; }
  mkdir -p "$r" && cat >"$r/anyrig-copy-end.service" <<'UNIT' || return 1
[Unit]
Description=anyrig: the time of this server is up
DefaultDependencies=no

[Service]
Type=oneshot
ExecStart=/usr/bin/systemctl --no-block poweroff
UNIT
  cat >"$r/anyrig-copy-end-$1.timer" <<UNIT || return 1
[Unit]
Description=anyrig: this server ends at $2 UTC
DefaultDependencies=no
Conflicts=shutdown.target
Before=shutdown.target

[Timer]
OnCalendar=$2 UTC
AccuracySec=1s
Unit=anyrig-copy-end.service
UNIT
  systemctl daemon-reload && systemctl start "anyrig-copy-end-$1.timer" && holds_there "$1" "$2" || return 1
  # From here on the server has its end twice, and then once.
  systemctl disable --now "anyrig-end-$1.timer" && rm -f "$d/anyrig-end-$1.timer" || return 1
  systemctl daemon-reload && holds_there "$1" "$2" && sync
}

# Puts it back. Where nothing is in the place for a copy, nothing has to be done.
show() {
  [ -e "$r/anyrig-copy-end-$1.timer" ] || { [ -n "$(timers)" ]; return; }
  set_timer "$1" "$2" && drop_hidden || return 1
  systemctl daemon-reload && holds "$1" "$2"
}

what=$1
shift
case $what in
  boot) boot "$@" ;;
  fresh) fresh "$1" ;;
  look) look ;;
  move) set_timer "$1" "$2" && only "$1" ;;
  only) only "$1" ;;
  hide) hide "$1" "$2" ;;
  show) show "$1" "$2" ;;
  sync) sync ;;
  *) exit 2 ;;
esac
