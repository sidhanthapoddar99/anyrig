#!/usr/bin/env bash
# dev/dev-stop.sh — `ctl dev stop`: stop the host processes ctl started for this checkout. This repo has
# no containers, so it is `ctl stop` under the name people look for after `ctl dev`.
set -euo pipefail
source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/../common/_lib.sh"; cd "$CTL_ROOT"

usage() { print_help "dev stop" "Stop the ctl dev apps." 'dev stop [--dry-run] [-h]' \
"Stops the host processes ctl started for this checkout: the dev apps and the Rust watcher.

Options
  --dry-run, -n   list what would stop, stop nothing
  -h, --help      show this help"; }

case "${1:-}" in
  -h|--help)    usage; exit 0 ;;
  --dry-run|-n) exec bash "$CTL_ROOT/scripts/dev/stop.sh" --dry-run ;;
  '')           exec bash "$CTL_ROOT/scripts/dev/stop.sh" ;;
  *)            die "unknown argument '$1' (see ctl dev stop -h)" ;;
esac
