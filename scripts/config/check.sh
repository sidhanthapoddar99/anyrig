#!/usr/bin/env bash
# config/check.sh — `ctl check`. Conformance floor: the rules the layout and env contract impose.
# Read-only. Prints every failure, exits non-zero if any. fastgate runs it as a target too.
set -euo pipefail
source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/../common/_lib.sh"; cd "$CTL_ROOT"
source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/../worktree/_git.sh"

usage() { print_help "check" "Conformance floor — layout, env contract, crate rules, brief." \
  'check [-h]' \
"Options
  -h, --help      show this help

Rules
  versions  no '<version>' placeholder left in .mise.toml or any app manifest (pyproject.toml,
            package.json, Cargo.toml, rust-toolchain.toml, go.mod) — a placeholder breaks every
            toolchain install
  env       .env.template has unique keys and blank secret values ·
            no root .env or .env.* tracked by git except .env.template ·
            every \${NAME} inside the root .env names a set key, no cycle ·
            CTL_RUST_DEBUG holds a value Cargo accepts
  storage   .env.template derives DATA_DIR and LOGS_DIR from \${BASE_DIR}, and BACKUP_DIR from
            \${LOGS_DIR} or \${BASE_DIR}, each below the line it reads ·
            in .env, no relative storage path resolves outside BASE_DIR (an absolute one is deliberate) ·
            with .env, the DATA_DIR, LOGS_DIR and BACKUP_DIR folders exist and the current user can write
            each (the fix names the chown)
  layout    no package.json / bun.lock / pnpm-workspace.yaml at the root or directly in apps/ ·
            no folder under apps/ that holds a manifest and child folders with manifests (a group
            folder such as a static-frontend group or packages/ is not a workspace) ·
            the root rule is skipped when AGENTS.md records 'root-manifest' under
            '## Exceptions to the standard layout' (an open-source package repo)
  brief     AGENTS.md exists at the repo root · every AGENTS.md has a CLAUDE.md beside it that is
            exactly '@AGENTS.md', and every CLAUDE.md has an AGENTS.md · each AGENTS.md is at most
            200 lines, all of them together at most 32 KiB, and none holds a date (YYYY-MM-DD)
  template  every shared helper in scripts/common/ matches scripts/common/template-core.sha256 outside
            its [ADAPT] blocks, unless AGENTS.md records 'template-core <path>' as an exception
  fastgate  fastgate.toml is set up, and its min-version is 0.7.0 or newer. While AGENTS.md records
            'fastgate-later' as an exception, a file not set up yet is a warning
  crates    every dependency between two crates of apps/anyrig is listed in its dependencies.toml ·
            every crate has a line there, below each crate it may use · no crate re-exports another
            crate's items · no crate depends on one that holds no code yet
  lint      every app ships its lint config with the complexity floor: [tool.ruff] in pyproject.toml,
            .oxlintrc.json beside package.json, clippy.toml beside Cargo.toml, .golangci.yml beside go.mod —
            a linter run without its config reports only its defaults, and ruff's default has no complexity rule
  size      a warning, never a failure: each source file in ctl, apps/ or scripts/ over 500 lines
            (generated files and SQL left out), unless AGENTS.md records 'size-cap <path>'
  pointers  no code or script names a skill page (references/NN_*.md) or a tracker issue
            (data/issues/<date>-…), unless AGENTS.md records 'doc-pointer <path>' as an exception
  conflicts no text file git sees holds a merge conflict marker (<<<<<<< or >>>>>>> at a line start),
            unless AGENTS.md records 'conflict-marker <path>' as an exception
  releases  each .github/workflows/release-*.yml names, in its env, a PART, a TAG_PREFIX and a
            RELEASE kind (npm crate pypi image files desktop), with no <placeholder> left and a DIR that exists ·
            every action in .github/workflows/ is pinned to a full commit, because a tag can be moved
            to other code

Every rule runs; nothing stops at the first failure. Exit 0 only when every rule passed.
"; }

is_help "${1:-}" && { usage; exit 0; }
# rc is the whole run; sf is the current step. fail() marks both. pass() prints the step's ok line
# only when nothing in that step failed, so an ok line is never printed under a failure.
rc=0; sf=0
fail() { err "$*"; rc=1; sf=1; }
# could_not_run — a check that cannot read its input is a failure, because it never proves a pass.
could_not_run() { fail "$*"; }
# exception_recorded <text> — 0 when a line under "## Exceptions to the standard layout" in AGENTS.md
# holds <text>, because a recorded exception is a decision, not drift.
exceptions=''
if [[ -f AGENTS.md ]]; then exceptions=$(awk '/^## Exceptions to the standard layout/{f=1;next} /^## /{f=0} f' AGENTS.md); fi
exception_recorded() { [[ $exceptions == *"$1"* ]]; }
# repo_files <dir>… — every file git sees below the dirs, untracked ones included; outside git, every
# file below them, build output left out.
repo_files() {
  if [[ $(git rev-parse --is-inside-work-tree 2>/dev/null) == true ]]; then
    git ls-files -co --exclude-standard -- "$@" | sort -u
  else
    find "$@" \( -name node_modules -o -name .git -o -name .worktrees -o -name target -o -name .venv \) -prune -o -type f -print 2>/dev/null \
      | sed 's|^\./||' | sort
  fi
}
pass() { (( sf )) || ok "$*"; }
step() { sf=0; printf '%s▸%s %s\n' "$C_CYN" "$C_RESET" "$*"; }
LOG_INDENT="  "

step "versions"
# Every file here holds a '<version>' placeholder in the shipped template. A placeholder in
# .mise.toml or a manifest makes mise, uv, cargo and go fail, so ctl setup refuses to run until
# each is resolved (with the user, never from memory).
manifest_list=$(mktemp) && sources=$(mktemp) && scan_hits=$(mktemp) || die "cannot create the temporary file lists"
trap 'rm -f "$manifest_list" "$sources" "$scan_hits"' EXIT
discover_source_manifests > "$manifest_list" || fail "source package discovery failed"
mapfile -d '' -t source_manifests < "$manifest_list"
for manifest in "$CTL_ROOT/.mise.toml" "$CTL_ROOT/mise.toml" "${source_manifests[@]}"; do
  [[ -f $manifest ]] || continue
  grep -qF '<version>' "$manifest" && fail "${manifest#"$CTL_ROOT/"} still holds '<version>' — resolve it before setup"
done
pass "no <version> placeholder in .mise.toml or an app manifest"

step "env contract"
# tracked env files: only the templates may be in git
while IFS= read -r f; do [[ $f == .env.template ]] || fail "$f is tracked by git — only .env.template may be committed"
done < <(git ls-files '.env' '.env.*' 2>/dev/null)
# template contract
known=()
for f in "${ENV_FILES[@]}"; do
  [[ -f $f.template ]] || { fail "$f.template missing"; continue; }
  mapfile -t -O "${#known[@]}" known < <(env_keys "$f.template")
done
while IFS= read -r key; do fail ".env.template: duplicate key $key"; done < <(printf '%s\n' "${known[@]}" | sort | uniq -d)
declare -A declared_secrets=()
for declarations in scripts/config/generated-credentials.conf scripts/config/required-credentials.conf; do
  [[ -f $declarations ]] || continue
  while read -r key remainder || [[ -n $key ]]; do
    [[ -z $key || $key == \#* ]] && continue
    [[ $key =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || { fail "$declarations: invalid credential name"; continue; }
    declared_secrets["$key"]=1
  done < "$declarations"
done
if [[ -f .env.template ]]; then
  while read_env_line key value; do
    [[ $key =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || continue
    [[ $key =~ _(PASSWORD|KEY|SECRET)(_|$) || -v declared_secrets["$key"] ]] || continue
    value="${value%$'\r'}"; value="${value%%[[:space:]]#*}"; value="${value%"${value##*[![:space:]]}"}"
    [[ -z $value ]] || fail ".env.template: $key must be blank"
  done < .env.template
fi
pass ".env.template: unique keys and blank secrets"

step "layout"
# The root-manifest exception: an open-source package repo whose root IS the published artifact
# records `root-manifest` under "## Exceptions to the standard layout" in AGENTS.md. Only the
# root rule is skipped for it; apps/ and group folders keep the rule.
root_manifest_ok=0
if exception_recorded 'root-manifest'; then
  root_manifest_ok=1; say "root-manifest exception recorded in AGENTS.md — root manifest allowed"
fi
manifests=(package.json bun.lock pnpm-workspace.yaml)
if (( ! root_manifest_ok )); then
  for f in "${manifests[@]}"; do [[ -e $f ]] && fail "$f exists at the root — each app owns its manifest; record 'root-manifest' in AGENTS.md if this repo is the package"; done
fi
for f in "${manifests[@]}"; do [[ -e apps/$f ]] && fail "apps/$f exists — apps/ is a folder of apps, not a workspace"; done
# a group folder (a static-frontend group, apps/packages/) holds children that each own a manifest.
# A manifest in the group folder itself is a workspace, which the layout forbids.
for d in apps/*/; do
  d=${d%/}
  for f in "${manifests[@]}"; do
    [[ -e $d/$f ]] || continue
    if compgen -G "$d/*/package.json" >/dev/null; then fail "$d/$f exists next to child manifests — $d is a group folder, not a workspace"; fi
  done
done
pass "no workspace at the root, in apps/, or in a group folder"

step "brief"
# AGENTS.md holds the instructions; the CLAUDE.md beside each one only imports it, because Claude Code
# reads CLAUDE.md and Codex reads AGENTS.md, and one text cannot drift. The limits keep the files short
# enough to be followed: Claude Code's guidance is under 200 lines a file, and Codex stops reading once
# all AGENTS.md files together pass 32 KiB. A date marks history, and the files state current rules.
BRIEF_MAX_LINES=200 BRIEF_MAX_BYTES=32768
# brief_files <name> — every file of that name git sees, or, outside git, every one below the root.
brief_files() {
  if [[ $(git rev-parse --is-inside-work-tree 2>/dev/null) == true ]]; then
    git ls-files -co --exclude-standard -- "$1" "*/$1" | sort -u
  else
    find . \( -name node_modules -o -name .git -o -name .worktrees -o -name target -o -name .venv \) -prune -o -name "$1" -print \
      | sed 's|^\./||' | sort
  fi
}
[[ -f AGENTS.md ]] || fail "AGENTS.md missing"
brief_bytes=0 brief_count=0
while IFS= read -r f; do
  [[ -f $f ]] || continue
  brief_count=$(( brief_count + 1 ))
  if [[ $f == */* ]]; then claude="${f%/*}/CLAUDE.md"; else claude=CLAUDE.md; fi
  if [[ -L $claude || ! -f $claude ]]; then fail "$claude missing — write it as the one line '@AGENTS.md'"
  elif text=$(<"$claude"); [[ ${text//[[:space:]]/} != "@AGENTS.md" ]]; then fail "$claude must be exactly '@AGENTS.md'"; fi
  read -r lines bytes < <(wc -lc < "$f"); (( lines <= BRIEF_MAX_LINES )) || fail "$f has $lines lines; the limit is $BRIEF_MAX_LINES — move detail to a README the file points at"
  brief_bytes=$(( brief_bytes + bytes ))
  while IFS= read -r hit; do fail "$f:$hit holds a date — state the current rule, and keep its history in git and the tracker"; done \
    < <(grep -nE '(^|[^0-9])20[0-9]{2}-[0-9]{2}-[0-9]{2}([^0-9]|$)' "$f" | cut -d: -f1)
done < <(brief_files AGENTS.md)
while IFS= read -r f; do
  [[ -e $f ]] || continue
  [[ -f "$(dirname "$f")/AGENTS.md" ]] || fail "$f has no AGENTS.md beside it — a CLAUDE.md only imports one"
done < <(brief_files CLAUDE.md)
(( brief_bytes <= BRIEF_MAX_BYTES )) || fail "the AGENTS.md files hold $brief_bytes bytes together; the limit is $BRIEF_MAX_BYTES — cut them, because Codex reads no further"
pass "$brief_count AGENTS.md file(s), $brief_bytes bytes, each with CLAUDE.md → AGENTS.md"

step "template core"
while IFS= read -r problem; do fail "$problem"; done < <(source scripts/common/_template-core.sh 2>/dev/null \
  || { echo "scripts/common/_template-core.sh is missing — copy scripts/common/ whole from the template"; exit; }; template_core_problems .)
pass "scripts/common/ matches the template outside its [ADAPT] blocks"

step "fastgate"
source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/_fastgate-rules.sh"

step "crates"
source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/_crate-checks.sh"
if metadata=$(crate_metadata); then
  check_crate_edges "$metadata"
  check_crate_reexports "$metadata"
else could_not_run "the crate rules did not run (named above)"; fi
pass "every dependency between crates is allowed in $CRATE_EDGES_FILE"

step "lint config"
# One config per ecosystem, beside the manifest, because a linter run without it reports only its
# defaults. Packages and the database folder count when they carry a manifest; node_modules never.
while IFS= read -r m; do
  d=${m%/*}
  case "${m##*/}" in
    pyproject.toml) grep -qE '^\[tool\.ruff' "$m" || fail "$m has no [tool.ruff] section — the complexity floor (C901 at 10) is unset" ;;
    package.json)   [[ -d $d/src ]] || continue   # a manifest with no source (packages/tsconfig) has nothing to lint
                    [[ -f $d/.oxlintrc.json ]] || fail "$d has no .oxlintrc.json — oxlint runs with defaults and no size or depth floor" ;;
    Cargo.toml)     [[ -f $d/clippy.toml ]] || fail "$d has no clippy.toml — the cognitive complexity threshold is unset" ;;
    go.mod)         [[ -f $d/.golangci.yml ]] || fail "$d has no .golangci.yml — gocyclo never runs" ;;
  esac
done < <(find apps -maxdepth 3 \( -name pyproject.toml -o -name package.json -o -name Cargo.toml -o -name go.mod \) \
          -not -path '*/node_modules/*' -not -path '*/target/*' -not -path '*/.venv/*' -not -path '*/crates/*' 2>/dev/null | sort)
pass "every app ships its lint config"

# The files the next two rules read, one name a line, listed once for both.
while IFS= read -r f; do if [[ -f $f ]]; then printf '%s\n' "$f"; fi; done < <(repo_files ctl apps scripts) > "$sources"

step "source size"
# A file past 500 lines is hard to read whole and often holds more than one job, so it is named. It
# is a warning, never a failure, because a long file can be the right shape. Generated files (under a
# generated/ folder or named *.gen.*), lock files and SQL migrations are not split by hand, so they do
# not count. A file that stays long on purpose is recorded as 'size-cap <path>' under the exceptions,
# which silences it.
SOURCE_WARN_LINES=500 long=0
# One wc counts them all, because a process for each file takes seconds in a large repo. wc also prints a
# total, one for each batch when the names do not fit on one command line, and in the C locale it says "total".
{ grep -E '(^ctl$|^(apps|scripts)/.*\.(py|ts|tsx|js|jsx|mjs|rs|go|sh|css)$)' "$sources" | grep -vE '/generated/|\.gen\.|\.d\.ts$|\.min\.js$' || true; } \
  | tr '\n' '\0' | LC_ALL=C xargs -0 -r wc -l -- > "$scan_hits" || fail "a source file could not be read (named above), so its size is unknown"
while read -r lines f; do
  (( lines > SOURCE_WARN_LINES )) && [[ $f != total ]] || continue
  exception_recorded "size-cap $f" && continue
  warn "$f has $lines lines — consider a split, or record 'size-cap $f' in AGENTS.md"; long=$(( long + 1 ))
done < "$scan_hits"
if (( long && sf )); then say "  $long file(s) over $SOURCE_WARN_LINES lines, among those that could be read"
elif (( long )); then say "  $long file(s) over $SOURCE_WARN_LINES lines (a warning; the check still passes)"
else pass "no source file over $SOURCE_WARN_LINES lines"; fi

step "doc pointers"
# Documentation points at code, never the reverse: a skill page, a tracker issue or a plan moves and
# renumbers, and no test reads a comment, so code that names one goes stale unnoticed. Markdown is the
# documentation side and is not read here. A file whose code names such a path on purpose is recorded
# as 'doc-pointer <path>' under the exceptions.
DOC_POINTER='references/[0-9]{2}[a-z]?_[a-z0-9-]+\.md|data/(issues|tasks|todo)/[0-9]{4}-'
# One grep reads them all. It exits 1 when nothing matches, and 2 when it could not read a file.
{ grep -v '\.md$' "$sources" || true; } | tr '\n' '\0' \
  | xargs -0 -r sh -c 'grep -HnIE --null -e "$0" -- "$@" || [ $? = 1 ]' "$DOC_POINTER" > "$scan_hits" \
  || fail "a file could not be read (named above), so the doc pointer rule did not finish"
while IFS= read -r -d '' f && IFS=: read -r line _; do
  exception_recorded "doc-pointer $f" && continue
  fail "$f:$line names a doc page or tracker issue — write the rule into the comment instead"
done < "$scan_hits"
pass "no code or script names a doc page or tracker issue"

step "conflict markers"
# A half-resolved merge can be staged and committed, and a Markdown or config file with markers breaks no
# build. ======= is not read, because it also underlines a Markdown heading, and a conflict always has the
# other two. A file that holds one on purpose is recorded as 'conflict-marker <path>' under the exceptions.
if [[ $(git rev-parse --is-inside-work-tree 2>/dev/null) != true ]]; then say "  not a git checkout — nothing to read"
else
  # git grep exits 1 when nothing matches, and more when it could not finish.
  git grep -nIE --untracked --null --no-color --no-column -e '^(<<<<<<<|>>>>>>>) ' > "$scan_hits" || [[ $? == 1 ]] \
    || fail "git grep did not finish, so the conflict marker rule did not either"
  while IFS= read -r -d '' f && IFS= read -r -d '' line && IFS= read -r _; do
    exception_recorded "conflict-marker $f" && continue
    fail "$f:$line holds a merge conflict marker — finish the merge, or record 'conflict-marker $f' in AGENTS.md"
  done < "$scan_hits"
  pass "no file holds a merge conflict marker"
fi

step "releases"
source "$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/../release/_workflows.sh"
mapfile -t release_files < <(release_workflows)
for f in "${release_files[@]}"; do
  kind=$(workflow_env "$f" RELEASE)
  if [[ " $RELEASE_KINDS " != *" $kind "* ]]; then fail "$f: RELEASE is '${kind}', not one of: $RELEASE_KINDS"; continue; fi
  left=$(awk '/^env:[[:space:]]*$/{f=1;next} /^[^[:space:]#]/{f=0} f' "$f" | sed 's/[[:space:]]#.*//' | grep -oE '^  [A-Z_]+: .*<[^>]*>' | sed -E 's/^  ([A-Z_]+):.*/\1/' | join_sp || true)
  [[ -z $left ]] || { fail "$f: fill the [ADAPT] values of $left"; continue; }
  for key in PART TAG_PREFIX; do
    [[ -n $(workflow_env "$f" "$key") ]] || fail "$f: its env sets no $key — take the workflow again from the project-release skill"
  done
  dir=$(workflow_env "$f" DIR); [[ -z $dir || -d $dir ]] || fail "$f: DIR names $dir, which is no folder"
done
unpinned=$(grep -nHE '^[[:space:]-]*uses:[[:space:]]*[^.[:space:]][^@[:space:]]*@' .github/workflows/*.y*ml 2>/dev/null | grep -vE '@[0-9a-f]{40}([[:space:]]|$)' || true)
[[ -z $unpinned ]] || fail "actions not pinned to a full commit: $(cut -d: -f1,2 <<<"$unpinned" | join_sp)"
pass "${#release_files[@]} release workflow(s), each filled in · every action pinned to a commit"

have_env=1; for f in "${ENV_FILES[@]}"; do [[ -f $f ]] || have_env=0; done
if (( have_env )); then
  # The same load ctl dev does: files skip-if-set, then every ${NAME} resolved. A
  # reference that does not resolve is a finding here, because ctl would hand it on as text.
  step "composed values (every \${NAME} in the env files names a set key)"
  load_env_files
  if expand_env_refs; then pass "every \${NAME} in the env files resolves"
  else fail "an env file holds a reference ctl cannot resolve — ctl dev would hand it on as text"; fi
  step "Rust settings (the RUST section holds values Cargo accepts)"
  if rust_env_apply; then pass "CTL_RUST_DEBUG is ${CTL_RUST_DEBUG:-empty, so Cargo.toml decides}"
  else fail "ctl dev would stop on CTL_RUST_DEBUG (named above)"; fi
fi

# check_storage_paths — every storage path hangs off BASE_DIR, so one setting moves them all.
# Template: a declared DATA_DIR or LOGS_DIR starts with ${BASE_DIR}, BACKUP_DIR with ${LOGS_DIR} or
# ${BASE_DIR}, and the referenced key sits on an earlier line, so the file reads top to bottom. Local .env: a relative
# path resolves against the repo root, not against BASE_DIR, so it stays behind when BASE_DIR moves.
# An absolute path there is taken as deliberate (a fast disk, a CI tmpfs).
check_storage_paths() {
  local n=0 line key parent parents derived value base dirs problem owned=''
  local -A at=() raw=()
  step "storage paths (every one hangs off BASE_DIR)"
  if [[ -f .env.template ]]; then
    while IFS= read -r line || [[ -n $line ]]; do
      (( ++n ))
      [[ $line =~ ^(BASE_DIR|DATA_DIR|LOGS_DIR|BACKUP_DIR)=(.*)$ ]] || continue
      value="${BASH_REMATCH[2]%$'\r'}"; value="${value%%[[:space:]]#*}"
      at[${BASH_REMATCH[1]}]=$n; raw[${BASH_REMATCH[1]}]="${value%"${value##*[![:space:]]}"}"
    done < .env.template
    for key in DATA_DIR LOGS_DIR BACKUP_DIR; do
      [[ -v at[$key] ]] || continue
      parents=BASE_DIR; [[ $key == BACKUP_DIR ]] && parents="LOGS_DIR BASE_DIR"
      derived=0
      for parent in $parents; do
        [[ ${raw[$key]} == "\${$parent}" || ${raw[$key]} == "\${$parent}/"* ]] || continue
        derived=1
        [[ -v at[$parent] ]] && (( at[$parent] < at[$key] )) \
          || fail ".env.template: $key reads \${$parent}, which is not declared above it"
      done
      (( derived )) || fail ".env.template: $key=${raw[$key]} does not derive from \${BASE_DIR} — moving BASE_DIR would leave it behind"
    done
  fi
  if [[ -f .env ]]; then
    load_env_files; expand_env_refs 2>/dev/null || true
    storage_path base "${BASE_DIR-.}"
    for key in DATA_DIR LOGS_DIR BACKUP_DIR; do
      [[ -v $key && ${!key} != /* && ${!key} != *'${'* ]] || continue
      storage_path value "${!key}"
      [[ $value == "$base" || $value == "$base"/* ]] \
        || fail ".env: $key=${!key} resolves to $value, outside BASE_DIR ($base) — derive it from \${BASE_DIR}, or write an absolute path if it lives elsewhere on purpose"
    done
    # The folders themselves: ctl writes logs and process records there, so the user who runs ctl must be
    # able to write each. A subshell resolves them, so the values above stay as written.
    if dirs=$(resolve_storage_dirs 2>&1 && printf '%s\n' "DATA_DIR=$DATA_DIR" "LOGS_DIR=$LOGS_DIR" "BACKUP_DIR=$BACKUP_DIR"); then
      while read_env_line key value; do
        problem=$(storage_dir_writable "$value") || fail ".env: $key — $problem"
      done <<< "$dirs"
      owned=", and $(id -un) can write each"
    else
      fail ".env: ctl cannot resolve the storage paths — $dirs"
    fi
  fi
  pass "DATA_DIR, LOGS_DIR and BACKUP_DIR derive from BASE_DIR$owned"
  if [[ -f .env ]]; then
    while IFS= read -r problem; do fail ".env: $problem"; done < <(url_credential_problems)
    pass "every credential a URL takes as it is holds only URL-safe characters"
  fi
}
check_storage_paths

LOG_INDENT=""; hr
(( rc == 0 )) && ok "check green" || err "check red — fix the lines above"
exit $rc
