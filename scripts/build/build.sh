#!/usr/bin/env bash
# build/build.sh — `ctl build`. One program: Vite writes apps/web/dist/, the Rust build packs that folder
# into the anyrig binary, and the binary lands in bin/anyrig. The order matters: a release build of the
# service refuses to start without apps/web/dist/, so a program never ships without its web app.
set -euo pipefail
source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/../common/_lib.sh"; cd "$CTL_ROOT"

usage() { print_help "build" "Build the web app and pack it into one program, bin/anyrig." \
  'build [--web] [-h]' \
"Options
  --web           build only the web app, apps/web/dist/
  -h, --help      show this help

Steps
  1. install the web app's locked dependencies and run its Vite build
  2. cargo build --release --locked of the anyrig program, with apps/web/dist/ inside it
  3. put the program at bin/anyrig

The program needs no Node and no web server. It is a full release build, so step 2 takes minutes."; }

web_only=0
while (( $# )); do case "$1" in
  -h|--help) usage; exit 0 ;;
  --web)     web_only=1; shift ;;
  *)         die "unknown argument: $1 (try ctl build --help)" ;;
esac; done

require_tools bun
step "web app"
(cd apps/web && bun install --frozen-lockfile && bun run build) || die "the web app did not build"
[[ -f apps/web/dist/index.html ]] || die "the Vite build left no apps/web/dist/index.html"
ok "apps/web/dist/"
(( ! web_only )) || exit 0

require_tools cargo
step "program (release build)"
target="$CTL_ROOT/apps/anyrig/target"
(cd apps/anyrig && cargo build --release --locked --package anyrig --target-dir "$target") || die "the program did not build"
mkdir -p bin
# A rename replaces the old program whole, even while it runs.
cp -- "$target/release/anyrig" bin/.anyrig.new
mv -- bin/.anyrig.new bin/anyrig
ok "bin/anyrig ($(du -h bin/anyrig | cut -f1))"
