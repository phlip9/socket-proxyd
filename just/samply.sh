#!/usr/bin/env bash
set -euo pipefail

# setup
just perf-check-not-paranoid
sample_rate=1999 # 997 # 97 # 3989
samply="$(which samply)"

# profile the cmd
sudo --preserve-env=PATH -- \
  "$samply" record \
  --rate $sample_rate \
  --cswitch-markers \
  --save-only \
  --output profile.json.gz \
  -- "$@"

# make profile user-owned
sudo chown --no-dereference "$USER:$USER" profile.json.gz
chmod a+r profile.json.gz
