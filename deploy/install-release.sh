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
  trap - EXIT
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
  local path
  for path in "$@"; do
    curl -fsS --retry 5 --retry-connrefused --retry-delay 1 --max-time 10 \
      -o /dev/null -w '%{http_code} %{url_effective}\n' "$path"
  done
}

case $component in
  site) health https://kurumi.world/ https://kurumi.world/keys https://kurumi.world/tools.html ;;
  guestbook) health https://kurumi.world/api/guestbook ;;
  sh) health https://sh.kurumi.world/ ;;
esac
