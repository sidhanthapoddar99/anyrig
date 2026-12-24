#!/usr/bin/env bash
# dev/stop.sh — `ctl stop`: every host process group this checkout recorded. `ctl dev stop` runs it too.
set -euo pipefail
source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/../common/_lib.sh"; cd "$CTL_ROOT"
source "$CTL_ROOT/scripts/dev/_stop.sh"

usage() { print_help stop "Stop this checkout's managed host processes; keep data." \
  'stop [--dry-run] [-h]' \
  $'Options\n  --dry-run    list owned targets without stopping or cleaning records\n  -h, --help   show this help\n\nStops recorded dev groups and watchers. Unrecorded port listeners are never killed.\nFailures return nonzero.'; }

dry=0
for argument in "$@"; do
  case "$argument" in
    --dry-run) dry=1 ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown argument: $argument (try ctl stop --help)" ;;
  esac
done

load_env_files
expand_env_refs || exit 1
resolve_storage_dirs || exit 1
stop_host_processes "$dry" || die "host shutdown incomplete"
(( dry )) && exit 0
ok "stopped; data is kept"
