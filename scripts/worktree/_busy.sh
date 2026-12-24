#!/usr/bin/env bash
# scripts/worktree/_busy.sh — does anything ctl started in a slot still run? SOURCE it after _env.sh.
# create and remove refuse a busy slot, because switching a branch under a running stack, dev loop or
# test run breaks it. trim (by hand or weekly) skips a slot whose processes or tests still run, because
# deleting build outputs under them breaks them. The three callers share slot_busy, and it judges
# each kind of thing by its own record:
#   processes   a process recorded under the slot's LOGS_DIR/run that may still run: the records
#               ctl dev and ctl build start write and ctl stop reads. process_live_records judges
#               them, as it does for ctl dev db stop, and a record it cannot verify counts too.
#   fastgate    a run, gate or merge in the slot: it holds fastgate-checkout.lock in the slot's git
#               folder to its end, a gate alone and several runs together (_slot_fastgate_reason).
#   containers  running containers of the slot's compose project: its .env's COMPOSE_PROJECT_NAME,
#               else its folder name as compose reads it. When docker_state says missing or stopped,
#               no container can run. Any other Docker failure counts as busy, because ctl cannot tell.
#               The trim leaves containers out: they run from images and read no build output, and
#               the data core outlives ctl dev on purpose.

# slot_busy <slot folder> [builds] — print each thing still running there, one per line, and return 0
# when there is any; 1 when the slot is idle. With builds, only processes and fastgate count.
slot_busy() {
  local reasons
  reasons=$(_slot_busy_reasons "$1" "${2:-}")
  [[ -n $reasons ]] || return 1
  printf '%s\n' "$reasons"
}

# The slot's .env is read in a subshell, so the caller's environment stays as it was. The slot's own
# keys replace any the caller has, because load_env_file never overwrites a variable that is set.
_slot_busy_reasons() (
  slot=$1 scope=$2
  cd -- "$slot" 2>/dev/null || { echo "its folder $slot cannot be opened"; exit 0; }
  CTL_ROOT=$slot
  unset COMPOSE_PROJECT_NAME "${WT_STORAGE_KEYS[@]}"
  if [[ -f .env ]]; then while IFS= read -r key; do unset "$key" 2>/dev/null || true; done < <(env_keys .env); fi
  load_env_file .env
  if expand_env_refs >/dev/null 2>&1 && resolve_storage_dirs >/dev/null 2>&1; then
    process_live_records || true
  else
    echo "its .env does not resolve LOGS_DIR, so ctl cannot tell whether a process it recorded still runs"
  fi
  _slot_fastgate_reason "$slot"
  [[ $scope != builds ]] || exit 0
  case $(docker_state) in missing|stopped) exit 0 ;; esac
  project=${COMPOSE_PROJECT_NAME:-$(wt_compose_name "${slot##*/}")}
  if ! ids=$(timeout 10 docker ps -q --filter "label=com.docker.compose.project=$project" 2>/dev/null); then
    echo "Docker did not answer, so ctl cannot tell whether containers of compose project $project run"
  elif [[ -n $ids ]]; then
    echo "$(wc -l <<< "$ids" | tr -d ' ') container(s) of compose project $project run"
  fi
)

# _slot_fastgate_reason <slot folder> — print a reason when fastgate works in the slot. A gate locks the
# file alone and a run shares it, so an exclusive flock that never waits fails while either is there.
_slot_fastgate_reason() {
  local lock fd
  lock=$(git -C "$1" rev-parse --absolute-git-dir 2>/dev/null)/fastgate-checkout.lock
  [[ -e $lock ]] || return 0
  if ! { exec {fd}<"$lock"; } 2>/dev/null; then
    echo "its fastgate lock $lock cannot be opened, so ctl cannot tell whether fastgate works there"; return 0
  fi
  flock -n -x "$fd" || echo "a fastgate run works there: $lock is held"
  exec {fd}<&-
}
