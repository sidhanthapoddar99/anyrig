# Watches for the word of the provider that it takes this server back. It runs as root in any plain sh, as
#   sh -c <this text> anyrig <seconds between two looks> <the check>
#
# The check is the provider's own. It ends with 0 and prints the moment when the server is taken back, with 1 when
# it is not, and with anything else when it cannot tell. The watch only writes the moment down. It never ends the
# server, sends nothing out of it and holds no login.
d=/etc/systemd/system
put() {
  cat >"$1.new" && chmod "$2" "$1.new" && mv -f "$1.new" "$1"
}
command -v systemctl >/dev/null 2>&1 || { echo 'it has no systemd' >&2; exit 1; }
umask 022
mkdir -p /etc/anyrig || exit 1
printf '%s\n' "$2" | put /etc/anyrig/notice-check 644 || exit 1
printf '%s\n' "$1" | put /etc/anyrig/notice-every 644 || exit 1
put /etc/anyrig/notice-watch 644 <<'WATCH' || exit 1
every=$(cat /etc/anyrig/notice-every)
while :; do
  said=$(sh /etc/anyrig/notice-check 2>/dev/null)
  if [ $? = 0 ]; then
    said=$(printf '%s\n' "$said" | head -n 1 | tr -d ' ')
    case $said in
      '' | *[!0-9]*) at=$(date -u -d "$said" +%s 2>/dev/null) ;;
      *) at=$said ;;
    esac
    # A notice without a moment that can be read is still one, and then it is now.
    [ -n "$at" ] || at=$(date -u +%s)
    mkdir -p /run/anyrig && chmod 755 /run/anyrig
    printf '%s\n' "$at" >/run/anyrig/notice.new && chmod 644 /run/anyrig/notice.new &&
      mv -f /run/anyrig/notice.new /run/anyrig/notice && exit 0
  fi
  sleep "$every"
done
WATCH
put "$d/anyrig-notice.service" 644 <<'UNIT' || exit 1
[Unit]
Description=anyrig: watches whether the provider takes this server back

[Service]
ExecStart=/bin/sh /etc/anyrig/notice-watch
Restart=on-failure
RestartSec=5

[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload && systemctl enable anyrig-notice.service >/dev/null 2>&1 &&
  systemctl start anyrig-notice.service
