#!/usr/bin/env bash
# Match Phaser's software ANGLE instead of the Linux CLI's hardware Vulkan.
set -eu
args=()
for arg in "$@"; do
  case "$arg" in
    --use-angle=*|--enable-features=Vulkan) ;;
    *) args+=("$arg") ;;
  esac
done
exec /usr/bin/google-chrome --use-angle=swiftshader --enable-unsafe-swiftshader "${args[@]}"
