#!/usr/bin/env bash
#
# Replaces the vendored Meshtastic protobufs with those of another upstream
# revision (a commit, tag or branch of github.com/meshtastic/protobufs):
#
#   tools/update-protobufs.sh <revision>
#
# Only the .proto files come across: the .options ones are nanopb's and mean
# nothing to prost.

set -euo pipefail

revision="${1:?usage: $0 <upstream revision>}"
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
trap 'rm -rf "${work:?}"' EXIT

git clone --quiet https://github.com/meshtastic/protobufs.git "$work/protobufs"
git -C "$work/protobufs" checkout --quiet "$revision"

rm -f protobufs/meshtastic/*.proto
cp "$work/protobufs"/meshtastic/*.proto protobufs/meshtastic/
cp "$work/protobufs/nanopb.proto" "$work/protobufs/LICENSE" protobufs/
git -C "$work/protobufs" rev-parse HEAD > protobufs/UPSTREAM_REV

echo "protobufs now at $(cat protobufs/UPSTREAM_REV); run cargo test"
