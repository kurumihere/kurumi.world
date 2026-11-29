#!/usr/bin/env bash
set -euo pipefail

HOST=${DEPLOY_HOST:-vps}
ROOT=/var/www/kurumi.world
URL=https://kurumi.world
TARGET=x86_64-unknown-linux-musl
BIN=guestbook/target/$TARGET/release/guestbook

cd "$(dirname "$(readlink -f "$0")")"

die() { echo "error: $*" >&2; exit 1; }

push() {
  [[ $(git branch --show-current) == master ]] || die "not on master"
  [[ -z $(git status --porcelain) ]] || die "uncommitted changes"
  git push -q origin master
}

site() {
  ssh "$HOST" "runuser -u www-data -- git -C $ROOT pull -q --ff-only && runuser -u www-data -- git -C $ROOT log --oneline -1"
}

guestbook() {
  (cd guestbook && cargo build -q --release --target "$TARGET")
  local here there
  here=$(sha256sum "$BIN" | cut -d' ' -f1)
  there=$(ssh "$HOST" 'sha256sum /usr/local/bin/guestbook 2>/dev/null | cut -d" " -f1' || true)
  [[ $here == "$there" ]] && return 0
  scp -q "$BIN" "$HOST":/tmp/guestbook.new
  ssh "$HOST" 'install -m 755 /tmp/guestbook.new /usr/local/bin/guestbook && rm /tmp/guestbook.new && systemctl restart guestbook && sleep 1 && systemctl is-active --quiet guestbook' || die "guestbook failed to start"
}

status() {
  local ok=1 code
  for path in / /keys /tools.html /api/guestbook; do
    code=$(curl -s -o /dev/null -w '%{http_code}' "$URL$path")
    printf '%-16s %s\n' "$path" "$code"
    [[ $code == 200 ]] || ok=0
  done
  printf '%-16s %s\n' "guestbook" "$(ssh "$HOST" systemctl is-active guestbook || true)"
  ((ok)) || die "check failed"
}

case ${1:-all} in
  all)       push; site; guestbook; status ;;
  site)      push; site; status ;;
  guestbook) guestbook; status ;;
  status)    status ;;
  logs)      shift; ssh -t "$HOST" journalctl -u guestbook -n 50 --no-pager "$@" ;;
  local)     echo "http://127.0.0.1:8737"; GB_STATIC="$PWD/public" GB_DB="${GB_DB:-/tmp/kurumi-guestbook.json}" cargo run -q --manifest-path guestbook/Cargo.toml ;;
  *)         echo "usage: $0 [all|site|guestbook|status|logs|local]" >&2; exit 1 ;;
esac
