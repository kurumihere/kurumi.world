#!/usr/bin/env bash
set -euo pipefail

target=${1:-}
case $target in all|guestbook|sh|site|build) ;; *) exit 64 ;; esac
if (( $# > 1 )); then
  [[ $# == 2 && $2 == --binary && ( $target == guestbook || $target == sh ) ]] || exit 64
fi
image=docker.io/library/rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT

build() {
  local crate=$1 binary=$2
  printf 'Building %s on %s as %s\n' "$binary" "$(uname -n)" "$(id -un)" >&2
  tar --exclude=target -cf - "$crate" | docker run --rm -i --platform linux/amd64 "$image" \
    sh -ec '
      mkdir /src
      tar -xf - -C /src
      cd "/src/$1"
      apt-get update -qq >&2
      apt-get install -y --no-install-recommends build-essential ca-certificates >&2
      rustup toolchain install 1.101.0 --profile minimal --no-self-update >&2
      chown -R "$3:$4" /src
      HOME=/src RUSTUP_TOOLCHAIN=1.101.0 \
        setpriv --reuid "$3" --regid "$4" --clear-groups cargo build --locked --release >&2
      cat "target/release/$2"
    ' _ "$crate" "$binary" "$(id -u)" "$(id -g)" > "$stage/$binary"
}

case $target in all|guestbook|build) build guestbook guestbook ;; esac
case $target in all|sh|build) build sh sh-server ;; esac
[[ $target != build ]] || exit 0

if [[ ${2:-} == --binary ]]; then
  binary=guestbook
  if [[ $target == sh ]]; then binary=sh-server; fi
  test -s "$stage/$binary"
  cat "$stage/$binary"
  exit 0
fi

cp deploy/install-release.sh "$stage/"
case $target in all|site) cp -a public "$stage/" ;; esac
case $target in
  all|sh)
    mkdir "$stage/sh"
    cp -a sh/public "$stage/sh/"
    ;;
esac
tar -C "$stage" -cf - .
