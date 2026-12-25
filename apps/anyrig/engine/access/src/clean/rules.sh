say() { printf '%s\000' "$@"; }
# Whether a program that does not say where it works may work here. One that began in a login of this user carries
# the number of that login, also when it is root by now. What the system started itself carries none. Where logins
# have no number nobody can tell. The programs that hold a login work in / and never say so.
hides() {
  { read -r s <"$proc/$1/stat"; } 2>/dev/null || return 1
  case ${s##*") "} in Z*|X*) return 1;; esac
  case ${s#*"("} in sshd*|"systemd) "*|"(sd-pam)) "*|"ssh-agent) "*) return 1;; esac
  login=; { read -r login <"$proc/$1/loginuid"; } 2>/dev/null
  [ -n "$login" ] || return 0
  case $mine in ''|4294967295) return 0;; esac
  [ "$login" = "$mine" ]
}
used() {
  if [ -r "$proc/self/stat" ]; then
    # Some systems show nobody the programs of others.
    [ -r "$proc/1/stat" ] || return 0
    mine=; { read -r mine <"$proc/self/loginuid"; } 2>/dev/null
    for l in "$proc"/[0-9]*/cwd; do
      i=${l#"$proc"/}; i=${i%/cwd}
      [ "$i" != "$$" ] || continue
      if at=$(readlink "$l" 2>/dev/null); then
        case $at in "$1"|"$1"/*) return 0;; esac
      elif hides "$i"; then return 0
      fi
    done
    return 1
  fi
  command -v lsof >/dev/null || return 0
  # Only root is told of the programs of root.
  all=$(sudo -n lsof -d cwd -Fn 2>/dev/null)
  [ -n "$all" ] || all=$(lsof -a -u "$(id -u)" -d cwd -Fn 2>/dev/null)
  [ -n "$all" ] || return 0
  printf '%s\n' "$all" | while read -r at; do
    case $at in n"$1"|n"$1"/*) echo used; break;; esac
  done | grep -q used
}
has_a_disk() {
  if [ -r "$proc/self/mountinfo" ]; then
    while read -r _ _ _ _ at _; do
      at=$(printf %b "$(printf %s "$at" | sed 's/\\\([0-7][0-7][0-7]\)/\\0\1/g')")
      case $at in "$1"|"$1"/*) return 0;; esac
    done <"$proc/self/mountinfo"
    return 1
  fi
  all=$(mount) || return 0
  case $all in *" on $1/"*|*" on $1 "*) return 0;; esac
  return 1
}
may_go() {
  t=$1; d=${t%/*}; n=${t##*/}; m=$d/.$n.anyrig
  if [ -L "$t" ]; then echo link; return; fi
  # A delete that came to its end leaves neither of the two.
  if [ ! -e "$t" ] && [ ! -e "$m" ] && [ ! -L "$m" ]; then echo gone; return; fi
  if [ ! -d "$m" ] || [ -L "$m" ]; then echo not-ours; return; fi
  if [ -d "$m/placing" ]; then echo placing; return; fi
  if [ ! -d "$t" ]; then echo gone; return; fi
  [ "$(find "$t" -prune -user "$(id -u)" 2>/dev/null)" = "$t" ] || { echo not-yours; return; }
  [ -f "$m/owner" ] && [ ! -L "$m/owner" ] || { echo not-ours; return; }
  { read -r first; read -r node; read -r server; read -r _; IFS= read -r path; } <"$m/owner" 2>/dev/null
  if [ "$first" != 'anyrig-folder 1' ] || [ "$node" != "$own_node" ] || [ "$server" != "$own_server" ] ||
    [ "$path" != "$t" ]; then echo not-ours; return; fi
  [ -f "$m/node" ] && [ "$(cat -- "$m/node")" = "$(node "$t")" ] || { echo not-ours; return; }
  if has_a_disk "$t"; then echo disk; return; fi
  if used "$t"; then echo used; return; fi
  echo may-go
}
