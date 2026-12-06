#!/usr/bin/env bash
# Runs a command in the development container (docker/dev.Dockerfile, docker-compose.dev.yml), with
# the project folder mounted at /work. From Git Bash on Windows and from Linux, from any folder.
#
#   scripts/dev.sh cargo test            run a command; its exit code is returned
#   scripts/dev.sh bash scripts/golden.sh check
#   scripts/dev.sh                       open a shell
set -euo pipefail
cd "$(dirname "$0")/.."
# Git Bash would rewrite arguments that look like paths (/work/...) into Windows paths.
export MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*'
docker info > /dev/null 2>&1 || { echo "Docker is not running: start Docker Desktop and retry." >&2; exit 125; }
[ $# -gt 0 ] || set -- bash
exec docker compose -f docker-compose.dev.yml run --rm dev "$@"
