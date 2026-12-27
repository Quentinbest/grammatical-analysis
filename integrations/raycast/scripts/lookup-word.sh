#!/usr/bin/env bash
# Required parameters:
# @raycast.schemaVersion 1
# @raycast.title Lookup Word
# @raycast.mode silent
#
# Optional parameters:
# @raycast.packageName Grammatical Analysis
# @raycast.argument1 { "type": "text", "placeholder": "English word" }

set -euo pipefail

RAW_TEXT="${1:-}"
if [ -z "$RAW_TEXT" ]; then
  echo "No word provided"
  exit 1
fi

ENCODED=$(python3 -c 'import sys, urllib.parse; print(urllib.parse.quote(sys.argv[1], safe=""))' "$RAW_TEXT")
URL="grammatical-analysis://lookup?text=${ENCODED}&sourceApp=Raycast"

if [ "${GA_DRY_RUN:-0}" = "1" ]; then
  printf '%s\n' "$URL"
else
  open "$URL"
fi
