#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$(readlink -f "$0")")"
host=${DEPLOY_HOST:-vps}
url=https://kurumi.world
sh_url=https://sh.kurumi.world

status() {
  for path in / /keys /tools.html /api/guestbook; do
    curl -fsS --max-time 10 -o /dev/null -w '%{http_code} %{url_effective}\n' "$url$path"
  done
  curl -fsS --max-time 10 -o /dev/null -w '%{http_code} %{url_effective}\n' "$sh_url/"
}

case ${1:-} in
  status) status; exit ;;
  logs) shift; exec ssh -t "$host" journalctl -u guestbook -n 50 --no-pager "$@" ;;
  local)
    echo "http://127.0.0.1:8737"
    GB_STATIC="$PWD/public" GB_DB="${GB_DB:-/tmp/kurumi-guestbook.json}" \
      exec cargo run --locked --manifest-path guestbook/Cargo.toml
    ;;
  *) echo "usage: $0 status|logs|local" >&2; exit 64 ;;
esac
