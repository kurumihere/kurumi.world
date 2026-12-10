#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$(readlink -f "$0")")"
source deploy/github-deployment.sh
host=${DEPLOY_HOST:-vps}
sh_host=${SH_DEPLOY_HOST:-server}
builder=${BUILD_HOST:-server}
url=https://kurumi.world
sh_url=https://sh.kurumi.world

status() {
  for path in / /keys /tools.html /api/guestbook; do
    curl -fsS --max-time 10 -o /dev/null -w '%{http_code} %{url_effective}\n' "$url$path"
  done
  curl -fsS --max-time 10 -o /dev/null -w '%{http_code} %{url_effective}\n' "$sh_url/"
}

case ${1:-} in
  all|site|sh|guestbook|build) target=$1 ;;
  status) status; exit ;;
  logs) shift; exec ssh -t "$host" journalctl -u guestbook -n 50 --no-pager "$@" ;;
  local)
    echo "http://127.0.0.1:8737"
    GB_STATIC="$PWD/public" GB_DB="${GB_DB:-/tmp/kurumi-guestbook.json}" \
      exec cargo run --locked --manifest-path guestbook/Cargo.toml
    ;;
  *) echo "usage: $0 all|site|sh|guestbook|build|status|logs|local" >&2; exit 64 ;;
esac
[[ $# == 1 ]] || exit 64

commit=$(git rev-parse --verify HEAD)
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
printf 'Using local commit %s\n' "$commit"

build() {
  git archive "$commit" | ssh -aT -o BatchMode=yes "$builder" "set -eu
    stage=\$(mktemp -d)
    trap 'rm -rf -- \"\$stage\"' EXIT
    tar -xmf - -C \"\$stage\"
    cd \"\$stage\"
    bash deploy/build-release.sh $target"
}

send() {
  local destination=$1 component=$2
  shift 2
  tar -C "$stage" -cf - install-release.sh "$@" |
    ssh -aT -o BatchMode=yes "$destination" "set -eu
      stage=\$(mktemp -d)
      trap 'rm -rf -- \"\$stage\"' EXIT
      tar -xmf - -C \"\$stage\"
      bash \"\$stage/install-release.sh\" $component \"\$stage\""
}

if [[ $target == build ]]; then
  build
  exit
fi

archive="$stage/release.tar"
build > "$archive"
tar -xmf "$archive" -C "$stage"
case $target in
  all|site)
    record_deployment kurumihere/kurumi.world "$commit" production-site "$url/" \
      send "$host" site public
    ;;
esac
case $target in
  all|guestbook)
    record_deployment kurumihere/kurumi.world "$commit" production-guestbook "$url/api/guestbook" \
      send "$host" guestbook guestbook
    ;;
esac
case $target in
  all|sh)
    record_deployment kurumihere/kurumi.world "$commit" production-sh "$sh_url/" \
      send "$sh_host" sh sh-server sh/public
    ;;
esac
