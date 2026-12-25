# Leaves a command running on the server. It stands inside the script that brings the command there, in the
# command's folder, with the command's words in "$@". `id`, `saved` and `begins` were set before it.
#
# A job begins at most once on a server: `begun` is made by whoever starts it, and nobody can make it twice.
umask 077
j=${HOME:?}/.anyrig/jobs/$id
if [ "$(id -u)" != 0 ]; then
  k=$(busctl get-property org.freedesktop.login1 /org/freedesktop/login1 \
    org.freedesktop.login1.Manager KillUserProcesses 2>/dev/null)
  [ "$k" = 'b true' ] && { echo kills-at-logout; exit 0; }
fi
command -v setsid >/dev/null 2>&1 || { echo no-setsid; exit 0; }
mkdir -p "$j" || { echo no-room; exit 0; }
if ! mkdir "$j/begun" 2>/dev/null; then
  [ -s "$j/pid" ] && { echo "begun $(cat "$j/pid") $(cat "$j/started") $(cat "$j/born" 2>/dev/null)"; exit 0; }
  echo unknown
  exit 0
fi
cat /proc/sys/kernel/random/boot_id >"$j/boot" 2>/dev/null || :
pwd -P >"$j/folder"
: >"$j/out"
: >"$j/err"
ANYRIG_JOB=$id ANYRIG_SAVED=$saved ANYRIG_NOTICE=/run/anyrig/notice
export ANYRIG_JOB ANYRIG_SAVED ANYRIG_NOTICE
# The small shell stays beside the command until it has ended, and writes down how, here and in the bucket for the
# saves. Its three streams lie on the server's disk, so it needs nobody who listens.
#
# It also begins what saves the work. The script out here gives up after some seconds on a busy server, and whoever asks
# again later only hears that the job runs. What saves is none of the job's own programs, so that a stop leaves it time
# for the last save.
setsid sh -c "$begins"'
j=$1
shift
born "$$" >"$j/born" 2>/dev/null
printf "%s\n" "$(date -u +%s)" >"$j/started" && printf "%s\n" "$$" >"$j/pid.new" && mv -f "$j/pid.new" "$j/pid" || exit 1
if [ -s "$j/save/save.sh" ]; then
  (unset ANYRIG_RUN; exec setsid sh "$j/save/save.sh" "$j" loop) &
fi
(exec "$@") >>"$j/out" 2>>"$j/err" </dev/null
c=$?
printf "%s %s\n" "$c" "$(date -u +%s)" >"$j/ended.new" && sync
mv -f "$j/ended.new" "$j/ended"
[ -s "$j/save/save.sh" ] || exit 0
unset ANYRIG_RUN
exec sh "$j/save/save.sh" "$j" ended
' anyrig "$j" "$@" </dev/null >/dev/null 2>&1 &
i=0
while [ ! -s "$j/pid" ] && [ "$i" -lt 100 ]; do
  sleep 0.1 2>/dev/null || sleep 1
  i=$((i + 1))
done
[ -s "$j/pid" ] || { echo unknown; exit 0; }
echo "begun $(cat "$j/pid") $(cat "$j/started") $(cat "$j/born" 2>/dev/null)"
