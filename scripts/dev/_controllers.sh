#!/usr/bin/env bash

# Helper processes an app needs beside it, one name per line. The shipped apps need none. A helper must
# never compile on an edit: a build belongs to app_build_cmd in _apps.sh.
controller_names() { :; }
controller_command() { app_cmd "$1"; }
controller_probe() { app_ready_cmd "$1"; }
controller_timeout() { app_ready_timeout "$1"; }
