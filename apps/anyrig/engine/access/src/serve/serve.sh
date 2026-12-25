# Runs a served model as a background job. Words: the model's ID, the name of its container or nothing, how Docker is
# called, and then the program, or the options, the image and the words behind it.
#
# Its secrets lie in a file that only this user can read, so none of them stands in a list of processes. What it prints
# goes through `hide`, which puts a mark in the place of each secret, before any of it is written down.
its=$HOME/.anyrig/serve/$1 box=$2 docker=$3
shift 3
if [ -n "$box" ]; then
  # One from before still holds the port and the GPU, because it is a child of Docker and of nobody else.
  $docker rm -f "$box" >/dev/null 2>&1
  [ -s "$its/env" ] && set -- --env-file "$its/env" "$@"
  # The words of Docker are plain, so the shell may split them.
  set -- $docker run --rm --name "$box" "$@"
elif [ -s "$its/env" ]; then
  while IFS= read -r one; do export "$one"; done <"$its/env"
fi
# Both streams go into one, because the last line says why it ended, and most programs write that as an error.
[ -s "$its/hide" ] || exec "$@" 2>&1
now=
sed -u -n p </dev/null 2>/dev/null && now=-u
{ { { "$@" 3>&- 4>&-; echo "$?" >&3; } 2>&1 | sed $now -f "$its/hide" >&4 3>&-; } 3>&1 | { read -r code; exit "${code:-1}"; }; } 4>&1
