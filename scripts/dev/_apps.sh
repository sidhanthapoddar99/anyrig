#!/usr/bin/env bash
# [ADAPT] the host apps — name → port → command. The ONE source for --help, --dry-run, and the run.
# Emitted as strings so help/dry-run print EXACTLY what runs (ports resolve from .env once loaded).
# `stop` is a `ctl dev` subcommand, so no app takes that name.
app_names() { printf '%s\n' service web; }
# [ADAPT] Rust host apps whose managed dev logs `ctl clean rust` may remove.
rust_app_names() { printf '%s\n' service; }
# port_of VAR — the value from .env. Under --help the env may be absent: print the key name instead of dying.
port_of()   { local v="$1"; if [[ -n "${!v:-}" ]]; then echo "${!v}"; elif [[ "${HELP_MODE:-0}" == 1 ]]; then echo "\$$v"; else die "$v is blank in .env"; fi; }
app_port()  { case "$1" in
  service)   port_of API_PORT ;;
  web)       port_of WEB_APP_PORT ;;
  *)         die "unknown app '$1' — one of: $(app_names | join_sp)" ;; esac; }
# The service runs in a home of its own, so development never reads or changes the real ~/.anyrig.
app_cmd()   { case "$1" in
  service)   printf 'env ANYRIG_HOME=%q bun run scripts/dev/rust-watch.ts' "${DATA_DIR:-$CTL_ROOT/data}/dev-home" ;;
  web)       printf 'bun --cwd apps/web run dev' ;;
  *)         die "unknown app '$1'" ;; esac; }

app_tools() { case "$1" in
  service) printf '%s\n' cargo bun watchexec ;;
  *) printf '%s\n' bun ;;
esac; printf '%s\n' curl; }

app_ready_cmd() { case "$1" in
  service) printf 'curl --fail --silent --max-time 1 %q' "http://127.0.0.1:$(app_port service)/api/version" ;;
  *) printf 'curl --fail --silent --max-time 1 %q' "http://127.0.0.1:$(app_port "$1")/" ;;
esac; }

# The first start of the service compiles the whole workspace, SQLite included, so it gets minutes.
app_ready_timeout() { case "$1" in service) printf '%s\n' 600 ;; *) printf '%s\n' 30 ;; esac; }
