#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$(readlink -f "$0")")"
host=${DEPLOY_HOST:-vps}
sh_host=${SH_DEPLOY_HOST:-server}
engine=${CONTAINER_ENGINE:-podman}
url=https://kurumi.world
sh_url=https://sh.kurumi.world
image=docker.io/library/rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578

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
  local crate=$1 binary=$2
  git archive "$commit" "$crate" | "$engine" run --rm -i --platform linux/amd64 "$image" \
    sh -ec '
      mkdir /src
      tar -xf - -C /src
      cd "/src/$1"
      apt-get update -qq >&2
      apt-get install -y --no-install-recommends build-essential ca-certificates >&2
      cargo build --locked --release
      cat "target/release/$2"
    ' _ "$crate" "$binary" > "$stage/$binary"
}

send() {
  local destination=$1 component=$2
  shift 2
  tar -C "$stage" -cf - install-release.sh "$@" |
    ssh -o BatchMode=yes "$destination" "set -eu
      stage=\$(mktemp -d)
      trap 'rm -rf -- \"\$stage\"' EXIT
      tar -xf - -C \"\$stage\"
      bash \"\$stage/install-release.sh\" $component \"\$stage\""
}

case $target in all|guestbook|build) build guestbook guestbook ;; esac
case $target in all|sh|build) build sh sh-server ;; esac
[[ $target != build ]] || exit 0

git show "$commit:deploy/install-release.sh" > "$stage/install-release.sh"
case $target in
  all|site)
    git archive "$commit" public | tar -xf - -C "$stage"
    send "$host" site public
    ;;
esac
case $target in all|guestbook) send "$host" guestbook guestbook ;; esac
case $target in
  all|sh)
    git archive "$commit" sh/public | tar -xf - -C "$stage"
    send "$sh_host" sh sh-server sh/public
    ;;
esac
