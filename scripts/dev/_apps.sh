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
# Where the build of the program writes and its start reads. A target folder set in the shell wins. The build
# names the folder too, so a Cargo config cannot move it away from the start.
service_target() { printf '%s' "${CARGO_TARGET_DIR:-apps/anyrig/target}"; }
# The service runs in a home of its own, so development never reads or changes the real ~/.anyrig.
app_cmd()   { case "$1" in
  service)   printf 'env ANYRIG_HOME=%q %q serve --port %q --page %q' \
               "${DATA_DIR:-$CTL_ROOT/data}/dev-home" "$(service_target)/debug/anyrig" "$(app_port service)" \
               "http://127.0.0.1:$(app_port web)" ;;
  web)       printf 'bun --cwd apps/web run dev' ;;
  *)         die "unknown app '$1'" ;; esac; }

# app_build_cmd APP — the build of an app that must compile before it runs; prints nothing for an app that
# reloads its own source. `ctl dev` runs it once before a start, and `ctl dev --build` runs it after the
# edits are done. Nothing watches the source, because a compile on every edit wears the disk and builds
# half-finished work. app_cmd starts the program this build wrote, never `cargo run`: that would compile
# again after the old app was stopped, and an edit that does not compile would leave the app down.
app_build_cmd() { case "$1" in
  service) printf 'cargo build --manifest-path apps/anyrig/Cargo.toml -p anyrig --bin anyrig --target-dir %q' "$(service_target)" ;;
esac; }

app_tools() { case "$1" in
  service) printf '%s\n' cargo ;;
  *) printf '%s\n' bun ;;
esac; printf '%s\n' curl; }

app_ready_cmd() { case "$1" in
  service) printf 'curl --fail --silent --max-time 1 %q' "http://127.0.0.1:$(app_port service)/api/version" ;;
  *) printf 'curl --fail --silent --max-time 1 %q' "http://127.0.0.1:$(app_port "$1")/" ;;
esac; }

# The build comes before the start and has no limit, so a start itself takes seconds.
app_ready_timeout() { printf '%s\n' 30; }
