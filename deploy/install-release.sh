#!/usr/bin/env bash
set -euo pipefail

component=$1
source_dir=$2
case $component in
  site)
    destination=/var/www/kurumi.world/public
    ;;
  guestbook)
    destination=/usr/local/bin/guestbook
    service=(systemctl)
    unit=guestbook.service
    ;;
  sh)
    destination="$HOME/sh/sh-server"
    service=(systemctl --user)
    unit=sh.service
    ;;
  *) exit 64 ;;
esac

parent=$(dirname "$destination")
exec 9>"$parent/.$component-deploy.lock"
flock -w 120 9
[[ -e $destination ]]
stage=$(mktemp -d "$parent/.deploy.XXXXXXXX")
swapped=no
public_swapped=no

exchange() { mv -T --exchange --no-copy -- "$1" "$2"; }

finish() {
  local result=$?
  trap - EXIT INT TERM
  if (( result != 0 )); then
    if [[ $swapped == yes ]]; then
      exchange "$stage/next" "$destination"
    fi
    if [[ $public_swapped == yes ]]; then
      exchange "$stage/public" "$HOME/sh/public"
    fi
    if [[ $component != site && $swapped == yes ]]; then
      "${service[@]}" restart "$unit"
    fi
  fi
  rm -rf -- "$stage"
  exit "$result"
}
trap finish EXIT
trap 'exit 1' INT TERM

case $component in
  site)
    cp -a -- "$source_dir/public" "$stage/next"
    chown -R www-data:www-data "$stage/next"
    ;;
  guestbook|sh)
    binary=${destination##*/}
    install -m 0755 "$source_dir/$binary" "$stage/next"
    ;;
esac

if [[ $component == sh ]]; then
  cp -a -- "$source_dir/sh/public" "$stage/public"
  exchange "$stage/public" "$HOME/sh/public"
  public_swapped=yes
fi
exchange "$stage/next" "$destination"
swapped=yes

if [[ $component != site ]]; then
  "${service[@]}" restart "$unit"
  "${service[@]}" is-active --quiet "$unit"
fi

health() {
  local url=$1 expected=$2 status
  for attempt in {1..6}; do
    if status=$(curl -fsS --max-time 10 -o "$stage/response" -w '%{http_code}' "$url") &&
       [[ $status == 200 ]]; then
      if [[ $expected == guestbook ]]; then
        if python3 -c 'import json, sys; sys.exit(not isinstance(json.load(sys.stdin), list))' < "$stage/response"; then
          return 0
        fi
      elif cmp -s -- "$expected" "$stage/response"; then
        return 0
      fi
    fi
    sleep 1
  done
  echo "Release verification failed for $url" >&2
  return 1
}

case $component in
  site)
    health https://kurumi.world/ "$destination/index.html"
    health https://kurumi.world/tools.html "$destination/tools.html"
    ;;
  guestbook) health https://kurumi.world/api/guestbook guestbook ;;
  sh) health https://sh.kurumi.world/ "$HOME/sh/public/index.html" ;;
esac

if [[ $component != site ]]; then
  "${service[@]}" is-active --quiet "$unit"
  pid=$("${service[@]}" show "$unit" -p MainPID --value)
  [[ $pid =~ ^[1-9][0-9]*$ && /proc/$pid/exe -ef $destination ]]
fi
