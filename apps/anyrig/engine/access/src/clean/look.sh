if [ -L "${w%/*}" ] || [ -L "$w" ] || [ ! -d "$w" ]; then say none "$w" "" "" "" ""; exit; fi
real=$(cd -P -- "$w" && pwd -P) || { say none "$w" "" "" "" ""; exit; }
say work "$real" "" "" "" ""
[ $# -gt 0 ] || for f in "$real"/* "$real"/.[!.]*; do
  n=${f##*/}
  case $n in
    .*.gone-rec_*) continue;;
    .*.anyrig) n=${n#.}; n=${n%.anyrig}; [ ! -d "$real/$n" ] || continue;;
  esac
  if [ -L "$f" ] || [ -e "$f" ]; then set -- "$@" "$n"; fi
done
for n; do
  t=$real/$n
  why=$(may_go "$t")
  kib=$(du -skx -- "$t" 2>/dev/null | cut -f 1)
  files=$(find "$t" -xdev ! -type d -exec printf '%.0sx' {} + 2>/dev/null | wc -c | tr -d ' ')
  sent=$(tr '\000\n' '\n ' <"$real/.$n.anyrig/last" 2>/dev/null | grep -c '^[fl]')
  say folder "$t" "$why" "$kib" "$files" "$sent"
done
