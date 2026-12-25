#!/usr/bin/env bash
# dev/dev.sh — `ctl dev [app…]`. The host dev loop: the Rust service and the web app, the web app
# with reload. The service is built once at its start and never on an edit. The web app's dev server sends
# /api to the service. The service runs in data/dev-home.
#
#   ctl dev                 in a terminal: pick the apps (multi-select, all preselected), then run them
#                           foreground with prefixed output — Ctrl-C stops them. No TTY or --nqa: every app.
#   ctl dev web             only this app, no prompt
#   ctl dev --detach        background them: logs → LOGS_DIR/dev/dev-<app>.log, records → LOGS_DIR/run/
#   ctl dev --build         after the edits: build the service once, then restart it detached
#   ctl dev --dry-run       print the host commands, run nothing
#   ctl dev stop            stop the apps (dev/dev-stop.sh)
set -euo pipefail
source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/../common/_lib.sh"; cd "$CTL_ROOT"

source "$CTL_ROOT/scripts/dev/_apps.sh"
source "$CTL_ROOT/scripts/dev/_controllers.sh"
source "$CTL_ROOT/scripts/dev/_stop.sh"

usage() { print_help "dev" "The Rust service, built once at its start, and the web app with reload." \
  'dev [app…] [-d|--detach] [--nqa] [--dry-run] [-h]
  ctl dev --build [app…]                     build the service once, then restart it
  ctl dev stop                               stop the apps (ctl dev stop -h)' \
"Arguments
  app…            which apps to run: $(app_names | join_sp)
                  (none given: interactive pick in a terminal, all preselected; else every app)

Direct  (the host command each app runs — what --dry-run prints; copy to run without ctl)
$(for a in $(app_names); do printf '  %-10s %s%s%s\n' "$a" "$C_GRN" "$(app_cmd "$a")" "$C_RESET"; done)

Options
  -d, --detach    run in the BACKGROUND: logs → LOGS_DIR/dev/dev-<app>.log, records → LOGS_DIR/run/.
                  Attach with 'ctl ps' → a; stop with ctl dev stop.
  --build         build the named apps, or every app with a build step, then restart them in the
                  background. A failed build leaves the running app as it is
  --nqa           no questions — skip the app picker; no apps named = every app
  --dry-run, -n   print what would run, run nothing
  -h, --help      show this help

The service uses its own home, DATA_DIR/dev-home, so it never touches the real ~/.anyrig. It is
built once before it starts. The first build compiles the whole workspace, which can take a few minutes.
No edit starts a build: finish the edits, then run ctl dev --build once. The web app reloads by itself.
Before startup, validate configuration and synchronize source dependencies with locked versions.
Missing settings point to ctl setup env. Help and dry-run do not install anything.
Run \`ctl clean rust\` after stopping the Rust app to remove its debug builds and managed logs."; }

# parse: positionals = apps, flags anywhere
apps=() dry=0 build=0 detach=0 nqa=0
while (( $# )); do case "$1" in
  -h|--help)     HELP_MODE=1 usage; exit 0 ;;
  --dry-run|-n)  dry=1; shift ;;
  -d|--detach)   detach=1; shift ;;
  --build)       build=1 detach=1; shift ;;
  --proxy)       die "--proxy is not supported; use the frontend dev server proxy" ;;
  --nqa|--no-questions-asked) nqa=1; shift ;;
  -*)            die "unknown flag '$1' (see ctl dev -h)" ;;
  *)             app_names | grep -qx "$1" || die "unknown app '$1' — one of: $(app_names | join_sp)"; apps+=("$1"); shift ;;
esac; done
# --build: only apps with a build step, and with none named every one of them
if (( build )); then
  if (( ${#apps[@]} == 0 )); then
    while IFS= read -r a; do [[ -z $(app_build_cmd "$a") ]] || apps+=("$a"); done < <(app_names)
    (( ${#apps[@]} )) || die "no app here has a build step (app_build_cmd in scripts/dev/_apps.sh)"
  fi
  for a in "${apps[@]}"; do
    [[ -n $(app_build_cmd "$a") ]] || die "$a has no build step: it reloads by itself, or its start command builds it"
  done
fi
# no apps named: pick in a terminal (same widget as `ctl up`), else every app
if (( ${#apps[@]} == 0 )); then
  mapfile -t ALL_APPS < <(app_names)
  if [[ -t 1 && -r /dev/tty && $nqa -eq 0 && $dry -eq 0 ]]; then
    tui_select --into apps --multi --preselect "$(IFS=,; echo "${ALL_APPS[*]}")" \
      --header "Apps — untick what should not run (Enter = every ticked one)" -- "${ALL_APPS[@]}" \
      || { say "cancelled."; exit 0; }
    printf '\n'
    (( ${#apps[@]} )) || die "no app selected — nothing to run"
  else apps=("${ALL_APPS[@]}"); fi
fi
require_env
resolve_storage_dirs

if (( dry )); then
  step "(dry-run — nothing started)"
  say "preflight   validate configuration → synchronize source dependencies"

  while IFS= read -r controller; do
    [[ -n $controller ]] || continue
    say "controller $controller   $(controller_command "$controller")"
  done < <(controller_names "${apps[@]}")
  for a in "${apps[@]}"; do
    [[ -z $(app_build_cmd "$a") ]] || say "build       $(app_build_cmd "$a")"
    say "$(printf '%-11s' "$a") $(app_cmd "$a")"
  done
  exit 0
fi

source "$CTL_ROOT/scripts/config/_validate-env.sh"
validate_dev_env
source "$CTL_ROOT/scripts/config/_discovery.sh"
step "ensuring configured toolchains and dependencies"
sync_source_dependencies --locked || die "dependency synchronization failed — resolve the error above; update a stale lockfile with its package manager"

for a in "${apps[@]}"; do
  mapfile -t app_requirements < <(app_tools "$a")
  require_tools "${app_requirements[@]}"
done
process_init

# Build before anything starts or stops, so a failed build changes nothing that runs. An app that is
# already up is built only for --build. A foreground ctl dev watches its own apps and would end when one
# is replaced under it, so --build refuses there.
for a in "${apps[@]}"; do
  build_cmd="$(app_build_cmd "$a")"
  [[ -n $build_cmd ]] || continue
  if (( build )); then
    for record in "$LOGS_DIR"/run/follow-dev-"$a"-*.process; do
      ! process_running "$record" || die "$a runs in a foreground ctl dev — press Ctrl-C there and run ctl dev again, which builds it once"
    done
  elif [[ -n "$(port_pid "$(app_port "$a")")" ]]; then continue; fi
  step "building $a"
  bash -c "$build_cmd" || die "the build of $a failed; nothing was started or stopped"
done

controllers=$(controller_names "${apps[@]}") || die "cannot resolve development controllers"
while IFS= read -r controller; do
  [[ -n $controller ]] || continue
  controller_ensure "$controller" || die "controller $controller is not ready; no apps launched"
done <<< "$controllers"

for a in "${apps[@]}"; do
  probe="$(app_ready_cmd "$a")"
  if (( build )); then
    listener="$(port_pid "$(app_port "$a")")"
    if [[ -n $listener ]]; then
      record="$(process_for_pid "$listener")" || die "$a's port is held by a process ctl did not start; stop it, then run ctl dev $a"
      process_stop "$record" "$CTL_ROOT" || die "could not stop the running $a"
    fi
    process_stop "$LOGS_DIR/run/dev-$a.process" "$CTL_ROOT" || die "could not stop the running $a"
  fi
  if [[ -n "$(port_pid "$(app_port "$a")")" ]]; then
    process_ready "$(app_ready_timeout "$a")" "$probe" || exit $?
    ok "$a already ready — skipping"
    continue
  fi
  step "starting $a — log: $LOGS_DIR/dev/dev-$a.log"
  process_start "dev-$a" "$CTL_ROOT" bash -c "$(app_cmd "$a")"
  if (( ! detach )); then
    process_start "follow-dev-$a-$$" "$CTL_ROOT" bash -c 'tail -n +1 -s .1 -f "$1" | while IFS= read -r line; do printf "[%s] %s\n" "$2" "$line" >&3; done' bash "$LOGS_DIR/dev/dev-$a.log" "$a" 3>&1
  fi
  process_ready "$(app_ready_timeout "$a")" "$probe" || exit $?
  ok "$a ready — log: $LOGS_DIR/dev/dev-$a.log"
done

if (( detach )); then
  process_check_all
  process_release
  say "attach: ctl ps → a   ·   stop the apps: ctl dev stop"
  exit 0
fi

(( ${#PROCESS_RECORDS[@]} )) || exit 0
step "ready — Ctrl-C stops this launch"
process_monitor
