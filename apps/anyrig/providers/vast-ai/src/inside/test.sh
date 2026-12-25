[ -n "$CONTAINER_ID" ] && [ -n "$CONTAINER_API_KEY" ] || exit 1
case $CONTAINER_ID in *[!0-9]*) exit 1 ;; esac
said=$(printf 'header = "Authorization: Bearer %s"\n' "$CONTAINER_API_KEY" |
  curl --silent --show-error --fail-with-body --max-time 30 --config - --request PUT \
    --header 'Content-Type: application/json' --data '{"state": "running"}' \
    --write-out '\n%header{date}' "https://console.vast.ai/api/v0/instances/$CONTAINER_ID/") || exit 1
printf '%s' "$said" | grep -Eq '"success" *: *true' || exit 1
said=$(printf '%s\n' "$said" | tail -n 1)
[ -n "$said" ] && there=$(date -u -d "$said" +%s) || exit 1
off=$(($(date -u +%s) - there))
[ "$off" -le 60 ] && [ "$off" -ge -60 ]
