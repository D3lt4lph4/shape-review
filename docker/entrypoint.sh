#!/bin/sh
# Copies a mounted folder of SSH keys to where ssh accepts them: a folder mounted from Windows
# has open permissions, which ssh refuses for a private key.
set -e
if [ -d /run/shape-ssh ] && [ -n "$(ls -A /run/shape-ssh 2>/dev/null)" ]; then
  mkdir -p "$HOME/.ssh"
  cp -r /run/shape-ssh/. "$HOME/.ssh/"
  chmod -R go-rwx "$HOME/.ssh"
fi
exec "$@"
