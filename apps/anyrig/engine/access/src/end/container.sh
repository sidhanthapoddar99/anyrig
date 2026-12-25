# The first process of a rented container, in any plain sh. Before this text stand the words that it goes by,
# `set -- <server> <end in seconds> <login key> <host key in base64>`, and the two calls of the provider:
# `would_end` shows that the end would work and changes nothing, and `ask_end` ends this server for good.
#
# A container has no systemd, and it bills on when it only turns itself off. So this process is the timer
# itself: it never leaves, it goes by the one moment in /etc/anyrig/end, and at that moment it asks the
# provider to end the server. The kernel lets nobody inside kill the first process, and without it the
# container is over. ssh opens last, so whoever gets in finds a server that has its end.
#
# Without a moment in those words the provider itself holds the end, and this process only takes the keys and
# keeps ssh open.
PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
export PATH
umask 022
d=/etc/anyrig r=/run/anyrig k=/etc/ssh/ssh_host_ed25519_key
server=$1 first=$2 login=$3 host=$4
say() { printf 'anyrig: %s\n' "$1" >&2; }
now() { date -u +%s; }
have() {
  command -v sshd >/dev/null || return 1
  [ -z "$first" ] || { command -v curl >/dev/null && [ -e /etc/ssl/certs/ca-certificates.crt ]; }
}

# The programs that this needs, where the image lacks them.
install() {
  have && return 0
  timeout 300 sh -c 'export DEBIAN_FRONTEND=noninteractive; apt-get -q update &&
    apt-get -q install -y --no-install-recommends openssh-server curl ca-certificates' >&2
  have
}

# Asks for the end again and again, with a minute between at most, because one lost call would let it bill on. An
# accepted one takes this process away with everything else. It never gives up on a call that the provider has
# taken as a test before, which the keys show, because nothing else ends this server. Without such a test the call
# may never work, and then it leaves after ten minutes: a container that has stopped bills for its disk alone.
finish() {
  trap - EXIT
  say "$1, so this server ends now"
  [ -n "$first" ] || exit 1
  since=$(now) wait=5
  while [ -e "$d/keys" ] || [ $(($(now) - since)) -lt 600 ]; do
    # The call comes first, because it may need nothing that has to be installed.
    ask_end || install
    sleep "$wait"
    wait=$((wait * 2))
    [ "$wait" -le 60 ] || wait=60
  done
  exit 1
}

# The one moment in the file. Anything else in there is no end, and then the time is over.
read_end() {
  e=$(cat "$d/end") || return 1
  case $e in '' | *[!0-9]*) return 1 ;; esac
  [ "${#e}" -le 11 ] && printf '%s' "$e"
}

# Leaves the moment in `end` and the time in `now`, and ends the server when the one has come.
check_end() {
  now=$(now)
  [ -n "$first" ] || return 0
  end=$(read_end) || finish 'its end cannot be read'
  [ "$now" -lt "$end" ] || finish 'its time is up'
}

put() { printf '%s\n' "$2" >"$1.new" && mv -f "$1.new" "$1"; }

open_ssh() {
  mkdir -p /run/sshd
  # Once only, because the server makes itself another host key later, and that one stays.
  if [ ! -e "$d/keys" ]; then
    rm -f /etc/ssh/ssh_host_* && mkdir -p /root/.ssh && chmod 700 /root/.ssh &&
      printf '%s\n' "$login" >/root/.ssh/authorized_keys && chmod 600 /root/.ssh/authorized_keys &&
      (umask 077 && printf '%s' "$host" | base64 -d >"$k") && ssh-keygen -y -f "$k" >"$k.pub" &&
      put "$d/keys" set || return 1
  fi
  # Settings of its own, because an image can bring some that let others in.
  printf '%s\n' 'Port 22' 'PidFile /run/sshd.pid' "HostKey $k" 'PermitRootLogin prohibit-password' \
    'AuthorizedKeysFile /root/.ssh/authorized_keys' 'PasswordAuthentication no' \
    'KbdInteractiveAuthentication no' 'UsePAM no' 'PrintMotd no' 'AcceptEnv LANG LC_*' \
    'Subsystem sftp internal-sftp' >"$d/sshd_config" || return 1
  serve
}

# Without the variables of this process, because a login has no need of the key for the provider's calls.
serve() { env -i PATH="$PATH" "$(command -v sshd)" -f "$d/sshd_config"; }
serves() { p=$(cat /run/sshd.pid 2>/dev/null) && grep -q sshd "/proc/$p/cmdline" 2>/dev/null; }

trap 'finish "its first process failed"' EXIT
# Taken and not ignored, because everything that is started here, down to a login's commands, would ignore them
# too, and then nobody could interrupt one.
trap : HUP INT TERM
mkdir -p "$d" "$r" || exit 1
if [ "$(cat "$d/server" 2>/dev/null)" != "$server" ]; then
  # The end comes first. The name says that it stands, so a later boot goes by the file, which may have moved.
  { [ -z "$first" ] || put "$d/end" "$first"; } && rm -f "$d/keys" && put "$d/server" "$server" && sync || exit 1
fi
check_end
# At a later boot the work of a person lies here and the end is set and ahead. Then only that moment ends the server,
# and not a network that comes up late. The loop below tests the end, and until that went well none is proved.
later=
[ ! -e "$d/keys" ] || later=1
install || [ -n "$later" ] || finish 'the programs that it needs could not be installed'
tested=0 tried=0
if [ -n "$first" ] && [ -z "$later" ]; then
  tries=0
  until would_end; do
    tries=$((tries + 1))
    [ "$tries" -lt 6 ] || finish 'the provider does not show that it could end itself'
    sleep 5
  done
  tested=$(now) tried=$tested
fi
is_open=
while :; do
  check_end
  # What this process goes by, for whoever looks over ssh.
  [ -z "$first" ] || put "$r/timer" "$$ $now $end $tested"
  if [ -z "$is_open" ]; then
    open_ssh || [ -n "$later" ] || finish 'ssh could not be opened'
    is_open=1
  fi
  serves || serve
  # Every five minutes, and every minute after a test that failed.
  if [ -n "$first" ] && [ $((now - tested)) -ge 300 ] && [ $((now - tried)) -ge 60 ] && [ $((end - now)) -gt 60 ]; then
    tried=$now
    would_end && tested=$(now)
  fi
  sleep 5
done
