#!/usr/bin/env bash
# dev/_stop.sh — stop this project's recorded host processes. Sourced after _lib.sh, with the env loaded
# and storage resolved. Ownership comes from process records with start identities, never from whatever
# listens on a port.

# stop_host_processes <dry> — stop or clean every record under LOGS_DIR/run. Returns 1 when a record
# cannot be verified or a group does not stop.
stop_host_processes() {
  local dry=$1 record pid result=0
  for record in "$LOGS_DIR"/run/*.process; do
    [[ -e $record || -L $record ]] || continue
    if (( dry )); then
      if [[ ! -L $record ]] && process_owned "$record" "$CTL_ROOT"; then
        say "would stop or clean record: ${record##*/}"
      else
        err "cannot establish project ownership: $record"; result=1
      fi
    elif process_stop "$record" "$CTL_ROOT"; then
      ok "stopped or cleaned: ${record##*/}"
    else
      err "could not stop: ${record##*/}"; result=1
    fi
  done
  for record in "$LOGS_DIR"/run/*.pid; do
    [[ -e $record || -L $record ]] || continue
    if [[ -L $record || ! -f $record ]]; then
      err "unsafe legacy record: $record"; result=1
    elif read -r pid < "$record" && [[ -n $(process_identity "$pid") ]]; then
      err "live PID-only record needs manual ownership verification: $record"; result=1
    elif (( dry )); then
      say "would clean stale legacy record: ${record##*/}"
    else
      rm -- "$record" || result=1
    fi
  done
  return "$result"
}
