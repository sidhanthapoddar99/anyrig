[ -n "$CONTAINER_ID" ] && [ -n "$CONTAINER_API_KEY" ] || exit 1
case $CONTAINER_ID in *[!0-9]*) exit 1 ;; esac
code=$(printf 'header = "Authorization: Bearer %s"\n' "$CONTAINER_API_KEY" |
  curl --silent --show-error --max-time 30 --config - --request DELETE \
    --output /dev/null --write-out '%{http_code}' \
    "https://console.vast.ai/api/v0/instances/$CONTAINER_ID/") || exit 1
[ "$code" = 200 ] || [ "$code" = 404 ]
