#!/usr/bin/env bash
# dev/ps.sh — `ctl ps`. The dev apps this checkout is running, port-first, and the sanctioned way to
# free those ports.
#
#   ctl ps                      interactive browser: hover a process — Enter = action menu ·
#                               a = attach · k = kill · q = quit  (arrows move; j/k vim-nav
#                               is off here because k kills)
#   ctl ps --list               the port map only (also the no-TTY behaviour)
#   ctl ps kill [port…] [-y]    free ports — no ports = interactive multi-select of the
#                               occupied ones; -y skips the confirm
#
# A process gets TERM, then KILL after a grace period. One started by `ctl dev` has a log in
# logs/dev/, which attach follows; anything else has no log to follow.
set -euo pipefail
source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/../common/_lib.sh"; cd "$CTL_ROOT"
source "$CTL_ROOT/scripts/dev/_apps.sh"

usage() { print_help "ps" "The dev apps this checkout runs: browse, attach, free." \
  'ps [--list] [kill [port…]] [-y] [-h]' \
"Subcommands
  (none)         interactive browser over the dev ports ($(app_names | join_sp)).
                 Hover a process:  Enter action menu · a attach · k kill · q quit
  --list         print the port map, then exit (no prompts; also what a no-TTY run does)
  kill [port…]   free the given ports; with none, pick interactively from the occupied
                 ones. A process gets TERM, then KILL.

Attach follows the process's output (Ctrl-C detaches, the process keeps running): tail -f of
its logs/dev/ file. A process that ctl dev did not start has no log and can't be attached.

Options
  -y, --yes      skip the confirmation before freeing
  -h, --help     show this help" \
"Every interactive free prints the exact 'ctl ps kill <ports> -y' that reproduces it."; }

# ── gather: ENTRIES of "plane|port|kind|id|desc" ──
pid_desc() { ps -o args= -p "$1" 2>/dev/null | head -1 | cut -c1-56; }

gather() {
  ENTRIES=(); local name p pid
  while IFS= read -r name; do
    p=$(app_port "$name"); pid="$(port_pid "$p")"
    [[ -n $pid ]] || continue
    ENTRIES+=("dev|$p|pid|$pid|$name — $(pid_desc "$pid")")
  done < <(app_names)
}

entry_label() {
  local plane port kind id desc; IFS='|' read -r plane port kind id desc <<<"$1"
  printf '%-7s :%-6s %s' "$plane" "$port" "$desc"
}

render_map() {
  section "ports — everything this project has listening"
  if (( ${#ENTRIES[@]} )); then
    printf '  %s%-7s %-7s %s%s\n' "$C_DIM" "plane" "port" "owner" "$C_RESET"
    local e; for e in "${ENTRIES[@]}"; do printf '  %s✓%s %s\n' "$C_GRN" "$C_RESET" "$(entry_label "$e")"; done
  else
    say "${C_DIM}nothing listening on the dev ports${C_RESET}"
  fi
}

free_entry() {  # TERM, then KILL
  local plane port kind id desc i; IFS='|' read -r plane port kind id desc <<<"$1"
  local record
  if record=$(process_for_pid "$id"); then
    process_stop "$record"
    ok "stopped owned process group on :$port"
    return 0
  fi
  step "kill $id   (frees :$port)"
  kill "$id" 2>/dev/null || { err "no such pid $id (already gone?)"; return 0; }
  for i in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$id" 2>/dev/null || { ok "freed :$port"; return 0; }; sleep 0.3; done
  kill -9 "$id" 2>/dev/null || true
  ok "freed :$port (needed KILL)"
}

attach_entry() {  # follow its log (execs — Ctrl-C detaches, the process keeps running)
  local plane port kind id desc f pid log=""; IFS='|' read -r plane port kind id desc <<<"$1"
  if f=$(process_for_pid "$id"); then
    log="$LOGS_DIR/dev/$(basename "$f" .process).log"
  fi
  [[ -n $log && -f $log ]] || { err "no log for pid $id — not started by 'ctl dev --detach', nothing to attach to"; return 1; }
  step "tail -f $log   (Ctrl-C detaches, pid $id keeps running)"
  exec tail -n 40 -f "$log"
}

do_kill() {  # $@ = requested ports (may be empty → interactive pick)
  local yes="$1"; shift; local want=("$@") targets=() e port matched labels=() choice=() i freed=() action=()
  local cli=0; (( ${#want[@]} )) && cli=1
  gather
  (( ${#ENTRIES[@]} )) || die "nothing is listening — no ports to free"
  while true; do
    targets=(); freed=()
    if (( cli )); then
      for port in "${want[@]}"; do
        matched=0
        for e in "${ENTRIES[@]}"; do [[ "$(cut -d'|' -f2 <<<"$e")" == "$port" ]] && { targets+=("$e"); matched=1; }; done
        (( matched )) || die "nothing of this project listens on :$port (ctl ps to see the map)"
      done
    else
      [[ -t 1 && -r /dev/tty ]] || die "no ports given and no TTY — usage: ctl ps kill <port…> [-y]"
      labels=(); for e in "${ENTRIES[@]}"; do labels+=("$(entry_label "$e")"); done
      choice=()
      tui_select --into choice --multi --header "Free which ports? (Space toggles, Enter confirms — none = cancel)" \
        -- "${labels[@]}" || { say "cancelled."; exit 0; }
      (( ${#choice[@]} )) || { say "nothing selected."; exit 0; }
      for i in "${!labels[@]}"; do
        for e in "${choice[@]}"; do [[ "${labels[$i]}" == "$e" ]] && targets+=("${ENTRIES[$i]}"); done
      done
      printf '\n'
    fi
    say "freeing:"
    for e in "${targets[@]}"; do say "  ${C_DIM}✗${C_RESET} $(entry_label "$e")"; freed+=("$(cut -d'|' -f2 <<<"$e")"); done
    (( yes )) && break
    [[ -t 1 && -r /dev/tty ]] || die "not a TTY and no -y — re-run with -y"
    printf '\n'
    action=()
    if (( cli )); then
      tui_select --into action --horizontal --header "Free these ports?" -- Free Cancel || { say "cancelled."; exit 0; }
    else
      tui_select --into action --horizontal --header "Free these ports?" -- Free Back Cancel || { say "cancelled."; exit 0; }
    fi
    case "${action[0]:-Cancel}" in
      Free) break ;;
      Back) printf '\n%s↻ starting over — re-pick ports%s\n\n' "$C_DIM" "$C_RESET"; continue ;;
      *)    say "cancelled."; exit 0 ;;
    esac
  done
  for e in "${targets[@]}"; do free_entry "$e"; done
  say "reproduce:  ${C_DIM}ctl ps kill ${freed[*]} -y${C_RESET}"
}

browse() {  # interactive: hover a process — Enter menu · a attach · k kill · q quit
  local labels=() sel=() action=() e i cur
  while true; do
    gather
    (( ${#ENTRIES[@]} )) || { say "${C_DIM}nothing listening — all quiet${C_RESET}"; return 0; }
    labels=(); for e in "${ENTRIES[@]}"; do labels+=("$(entry_label "$e")"); done
    sel=()
    tui_select --into sel --keys "a k" \
      --header "Processes — everything this project is running" \
      --hint "↑/↓ move · Enter options · a attach · k kill · q quit" \
      -- "${labels[@]}" || return 0
    cur=""; for i in "${!labels[@]}"; do [[ "${labels[$i]}" == "${sel[0]:-}" ]] && cur="${ENTRIES[$i]}"; done
    [[ -n $cur ]] || return 0
    case "${TUI_SELECT_KEY:-}" in
      a) attach_entry "$cur" || true ;;
      k) printf '\n'; free_entry "$cur"
         say "reproduce:  ${C_DIM}ctl ps kill $(cut -d'|' -f2 <<<"$cur") -y${C_RESET}"; printf '\n' ;;
      *) printf '\n'
         action=()
         tui_select --into action --horizontal --header "$(entry_label "$cur")" -- Attach "Free port" Back || return 0
         case "${action[0]:-Back}" in
           Attach)      attach_entry "$cur" || true ;;
           "Free port") printf '\n'; free_entry "$cur"
                        say "reproduce:  ${C_DIM}ctl ps kill $(cut -d'|' -f2 <<<"$cur") -y${C_RESET}"; printf '\n' ;;
         esac ;;
    esac
  done
}

# ── parse ──
sub="" yes=0 list=0 ports=()
while (( $# )); do case "$1" in
  kill)      sub=kill; shift ;;
  --list|-l) list=1; shift ;;
  -y|--yes)  yes=1; shift ;;
  -h|--help) usage; exit 0 ;;
  *)         [[ $sub == kill && $1 =~ ^[0-9]+$ ]] && { ports+=("$1"); shift; } \
               || die "unknown arg: $1 (try ctl ps --help)" ;;
esac; done

load_env_files
expand_env_refs || exit 1
resolve_storage_dirs || exit 1

if [[ $sub == kill ]]; then do_kill "$yes" ${ports[@]+"${ports[@]}"}; exit 0; fi

gather
render_map
if (( list )) || [[ ! -t 1 || ! -r /dev/tty ]]; then exit 0; fi
printf '\n'
browse
