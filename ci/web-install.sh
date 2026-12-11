#!/bin/sh
set -eu
sum=$({ sha256sum package-lock.json 2>/dev/null || shasum -a 256 package-lock.json; } | cut -d' ' -f1)
stamp=node_modules/.lock.sha256
if [ -d node_modules ] && [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$sum" ]; then
  exit 0
fi
npm ci --no-audit --no-fund
printf '%s\n' "$sum" > "$stamp"
