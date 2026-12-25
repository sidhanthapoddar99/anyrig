# Fetches a container image, as root. $1 is the image. $2 is its registry and $3 the user there, both empty for an
# image that needs no login. The password comes over the input, so it stands on no command line.
fail() {
  echo "anyrig: $1" >&2
  exit 1
}
# Also for one that is there and does not answer, because nothing could run in it.
docker version >/dev/null 2>&1 || {
  echo none
  exit 0
}
umask 077
base=/run/anyrig/
mkdir -p "$base" || fail 'the folder for the login could not be made'
# docker writes a login into a file. This folder goes before the script ends, and /run is empty after a restart.
pass=$(mktemp -d "${base}pass-XXXXXXXXXX") || fail 'the folder for the login could not be made'
trap 'rm -rf "$pass"' EXIT
trap 'exit 1' HUP INT TERM PIPE
DOCKER_CONFIG=$pass
export DOCKER_CONFIG
if [ -n "$2" ]; then
  docker login --username "$3" --password-stdin "$2" >/dev/null 2>&1 || fail 'its registry did not take the login'
fi
docker pull --quiet "$1" >/dev/null </dev/null || fail 'docker could not fetch it'
rm -rf "$pass"
docker image inspect --format '{{range .RepoDigests}}{{println .}}{{end}}' "$1" </dev/null || fail 'docker does not know its digest'
if command -v nvidia-smi >/dev/null 2>&1 && nvidia-smi -L >/dev/null 2>&1; then
  echo gpus
fi
