u=$(uname -s)
say() { [ -z "$2" ] || printf '%s=%s\n' "$1" "$2"; }
say kernel "$u"
say arch "$(uname -m)"
unset OMP_NUM_THREADS OMP_THREAD_LIMIT
if [ "$u" = Darwin ]; then
  say system "macOS $(sw_vers -productVersion)"
  say cpus "$(sysctl -n hw.logicalcpu)"
  say memory_bytes "$(sysctl -n hw.memsize)"
  say load "$(sysctl -n vm.loadavg | tr -d '{}' | awk '{ print $1 }')"
else
  say system "$(sed -n 's/^PRETTY_NAME=//p' /etc/os-release | head -n 1 | tr -d '"')"
  say cpus "$(nproc || getconf _NPROCESSORS_ONLN)"
  say memory_kib "$(awk '$1 == "MemTotal:" { print $2 }' "$proc/meminfo")"
  say free_memory_kib "$(awk '$1 == "MemAvailable:" { print $2 }' "$proc/meminfo")"
  say load "$(cut -d ' ' -f 1 "$proc/loadavg")"
  if command -v nvidia-smi >/dev/null; then
    nvidia-smi --query-gpu=name,memory.total --format=csv,noheader,nounits | head -n 64 | sed 's/^/gpu=/'
    say gpus asked
  elif [ -r /sys/bus/pci/devices ] && cat /sys/bus/pci/devices/*/vendor >/dev/null; then
    case " $(cat /sys/bus/pci/devices/*/vendor | tr '\n' ' ')" in
      *" 0x10de "*|*" 0x1002 "*) ;;
      *) say gpus none ;;
    esac
  fi
fi
d=$w
while [ ! -d "$d" ]; do case $d in */*) d=${d%/*}; d=${d:-/};; *) d=/;; esac; done
say free_disk_kib "$(df -kP -- "$d" | awk 'NR == 2 { print $4 }')"
for t in tar git setsid; do command -v "$t" >/dev/null && say tool "$t"; done
say clock "$(date +%s)"
say end yes
