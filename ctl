#!/usr/bin/env bash
# ctl — anyrig control plane. The one way to run, build and check this repo.
#
# A THIN ROUTER. It sources scripts/common/_lib.sh and dispatches each subcommand to its worker
# (scripts/<group>/<name>.sh). Every command supports -h / --help; colors auto-disable when piped or
# NO_COLOR is set.
#
# To add a verb: one worker at scripts/<group>/<name>.sh (preamble from _lib.sh, a usage()), one `row`
# in ctl_help below, one `run <group>/<name>` line in the case. Logic never lives in this file.
#
#   Development    dev · dev stop · ps · stop · build · clean rust
#   Configuration  setup [env] · check · status
#   Worktrees      worktree create|list|remove|trim (named worktrees on a pool of warm slots in .worktrees/)

set -euo pipefail
# The physical path (pwd -P): a checkout reached through a symlink still has one path, and builds,
# process records and locks must all see that one path.
CTL_ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
source "$CTL_ROOT/scripts/common/_lib.sh"
cd "$CTL_ROOT"

# route to a worker: ctl <cmd> → exec scripts/<file>.sh, passing the rest verbatim
run() { local s="$CTL_ROOT/scripts/$1.sh"; shift; [[ -f $s ]] || die "missing $s — ship it in scripts/"; exec bash "$s" "$@"; }

ctl_help() {
  printf '%s%s%s — control plane. One entrypoint for development, builds and checks.\n\n' "$C_B$C_CYN" "ctl" "$C_RESET"
  printf '%sDevelopment%s\n' "$C_B" "$C_RESET"
  row "dev [service|web] [--detach]"    "the Rust service, built once, and the web app with reload, in data/dev-home"
  row "dev --build"                     "after the edits: build the service once, then restart it"
  row "dev stop"                        "stop the dev apps"
  row "ps [--list | kill [port…]]"      "browse what is running — attach · kill · port map"
  row "stop [--dry-run]"                "stop everything this checkout started"
  row "build [--web]"                   "the web app packed into one program, bin/anyrig · --web: only the web app"
  row "clean rust [--dry-run]"          "remove local Rust debug builds and managed Rust dev logs"
  printf '\n%sTesting%s (fastgate runs the tests and checks, in a worktree; more: fastgate --help)\n' "$C_B" "$C_RESET"
  row "fastgate run [--delta <base>]"   "lint, type checks, tests and ctl check of the whole repo · --delta main: what the branch reaches"
  row "fastgate run <check> [--filter <name>]" "one boundary or check, or the cases a name matches · --only tests: the tests alone"
  row "fastgate plan --delta <base>"    "what a run would cover, without running it"
  row "fastgate why <check>"            "why a check ran or was reused"
  row "fastgate last --failed"          "the last failure again, in full"
  row "fastgate merge <branch>"         "land a worktree branch: merge, check, move the default branch; never pushes"
  row "fastgate tui"                    "the live view of every run on this machine"
  printf '\n%sConfiguration%s\n' "$C_B" "$C_RESET"
  row "setup"                           "create .env and the storage dirs, install toolchains + deps"
  row "setup env"                       "only .env and the storage dirs — installs nothing"
  row "check"                           "the repo contract — layout, env contract, crate rules, brief"
  row "status"                          "config doctor (env · runtimes · deps)"
  printf '\n%sWorktrees%s (work in the warm slot .worktrees/slot-<n> that create prints)\n' "$C_B" "$C_RESET"
  row "worktree create <name> [--from R]" "put a free slot on branch <name> and print its path"
  row "worktree list"                   "each slot: branch or free · clean or dirty · merged · builds · last use"
  row "worktree remove <name>"          "free the slot of a clean, merged branch; keep the branch and the builds"
  row "worktree trim [--days N] [--dry-run]" "delete Cargo outputs no build used for N days, in every slot"
  printf '%s-h/--help works on every command:  ctl <command> --help%s\n' "$C_DIM" "$C_RESET"
}

cmd="${1:-help}"; shift || true
# WORKTREE_ONLY, on unless 0, keeps the main tree for git, ctl setup and ctl worktree: the verbs that
# write build outputs into a checkout refuse there (worktree_guard). setup is never guarded, because a
# new checkout must always be able to set itself up.
case "$cmd" in dev|build) source "$CTL_ROOT/scripts/worktree/_pool.sh"; worktree_guard "$cmd" "$@" ;; esac
case "$cmd" in
  # ── development ──────────────────────────────────────────
  dev)      case "${1:-}" in
              stop) shift; run dev/dev-stop "$@" ;;
              *)    run dev/dev "$@" ;;
            esac ;;
  ps)       run dev/ps        "$@" ;;
  stop)     run dev/stop      "$@" ;;
  build)    run build/build   "$@" ;;
  clean)    case "${1:-}" in
              rust) shift; run dev/clean "$@" ;;
              ""|-h|--help) run dev/clean --help ;;
              *) err "unknown clean target: $1"; say "run ${C_B}ctl clean rust${C_RESET}"; exit 1 ;;
            esac ;;
  # ── configuration ────────────────────────────────────────
  setup)    run config/setup  "$@" ;;   # `setup env` too: one worker, one env step
  check)    run config/check  "$@" ;;
  status)   run config/status "$@" ;;
  # ── worktrees ────────────────────────────────────────────
  worktree) run worktree/worktree "$@" ;;
  # ── meta ─────────────────────────────────────────────────
  help|-h|--help) ctl_help | help_wrap ;;
  *)        err "unknown command: $cmd"; say "run ${C_B}ctl --help${C_RESET} for the command list"; exit 1 ;;
esac
