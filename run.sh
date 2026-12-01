#!/usr/bin/env bash
# Runs the editor (the main executable). sdl3-sys fails to link when the build
# path has spaces, so build into a target dir without them. Override with CARGO_TARGET_DIR.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/sage-target}"
cd "$(dirname "$0")" && exec cargo run -- "${@:-play}"
