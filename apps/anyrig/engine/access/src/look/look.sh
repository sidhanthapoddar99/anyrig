# One look at a server: what its kernel has counted until now, and what is in use. It runs in any plain sh, as
# the user of the server, and changes nothing there.
#
# It prints one line for each thing that it could read, and nothing for what it could not, so that a missing
# answer is never taken for a zero. It never reads the name, the words or the variables of a process, because a
# secret can stand there. Only a test sets ANYRIG_LOOK_ROOT, to a folder with files of its own.
R=${ANYRIG_LOOK_ROOT:-}
echo 'look 1'

read -r u v <"$R/proc/uptime" && echo "up $u"

# Its share of the host, when it is a container. /proc there shows the whole host.
box=
C=$R/sys/fs/cgroup
if [ -r "$C/memory.current" ]; then
  box=1
  b= q=max w=100000 m=max i=0
  while read -r k v; do [ "$k" = usage_usec ] && b=$v; done <"$C/cpu.stat"
  read -r q w <"$C/cpu.max"
  read -r c <"$C/memory.current"
  read -r m <"$C/memory.max"
  while read -r k v; do [ "$k" = inactive_file ] && i=$v; done <"$C/memory.stat"
  [ -n "$b" ] && [ -n "$c" ] && echo "box $b $q $w $(nproc || echo 0) $c $m $i"
elif [ -e "$R/.dockerenv" ] || [ -e "$R/run/.containerenv" ]; then
  box=1
  echo 'box unread'
else
  while read -r v; do
    case $v in *docker*|*kubepods*|*containerd*|*libpod*|*lxc*) box=1; echo 'box unread'; break;; esac
  done <"$R/proc/1/cgroup"
fi

n=0
while read -r k v; do
  case $k in
    cpu) echo "cpu $v";;
    cpu*) n=$((n+1));;
    *) break;;
  esac
done <"$R/proc/stat"
echo "cores $n"

t= y=
while read -r k v w; do
  case $k in MemTotal:) t=$v;; MemAvailable:) y=$v; break;; esac
done <"$R/proc/meminfo"
[ -n "$t" ] && [ -n "$y" ] && echo "memory $t $y"

df -Pk / | while read -r d s v w; do
  case $s in ''|*[!0-9]*) ;; *) echo "disk $s $v";; esac
done

# What only stands for another device, such as a bridge, would count everything twice.
N=
for x in "$R"/sys/class/net/*; do
  [ -e "$x/device" ] && [ ! -e "$x/master/device" ] && N="$N $x/statistics"
done
[ -n "$N" ] || for x in "$R"/sys/class/net/*; do
  [ "${x##*/}" = lo ] || [ ! -r "$x/statistics/rx_bytes" ] || N="$N $x/statistics"
done
if [ -n "$N" ]; then
  q=0 s=0
  for x in $N; do
    read -r v <"$x/rx_bytes" && q=$((q+v))
    read -r v <"$x/tx_bytes" && s=$((s+v))
  done
  echo "net $q $s"
fi

# "It has none" and "nobody can tell" are two answers. A card of NVIDIA or AMD that nothing here can ask, and a
# chip of Google's, are the second one.
if command -v nvidia-smi >/dev/null; then
  nvidia-smi --query-gpu=index,utilization.gpu,memory.used,memory.total --format=csv,noheader,nounits |
    while read -r x; do echo "gpu $x"; done
  echo 'gpu asked'
else
  g=none
  [ ! -e "$R/dev/accel0" ] && [ ! -e "$R/dev/kfd" ] || g=unread
  for x in "$R"/sys/bus/pci/devices/*; do
    read -r c <"$x/class" || continue
    case $c in 0x03*|0x12*) ;; *) continue;; esac
    read -r v <"$x/vendor"
    case $v in 0x10de|0x1002) g=unread;; esac
  done
  echo "gpu $g"
fi
echo 'end'
