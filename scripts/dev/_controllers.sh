#!/usr/bin/env bash

# The service runs under one watcher, which rebuilds and restarts it after an edit.
controller_names() {
  local app
  for app in "$@"; do
    if [[ $app == service ]]; then printf '%s\n' service; fi
  done
}
controller_command() { app_cmd "$1"; }
controller_probe() { app_ready_cmd "$1"; }
controller_timeout() { app_ready_timeout "$1"; }
