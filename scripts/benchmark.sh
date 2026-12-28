#!/usr/bin/env bash
# Lightweight local performance/boot telemetry; writes a report to stdout.
set -u
ROOT=${MARTA_ROOT:-/var/lib/marta}
now_ms() { date +%s%3N 2>/dev/null || echo $(( $(date +%s) * 1000 )); }

echo "== Marta benchmark $(date -u +%Y-%m-%dT%H:%M:%SZ) =="
echo "root: $ROOT"
if [ -r /proc/uptime ]; then
  echo "uptime_s: $(cut -d' ' -f1 /proc/uptime)"
fi
if [ -r /proc/meminfo ]; then
  echo "mem_available_kb: $(awk '/MemAvailable:/ {print $2}' /proc/meminfo)"
fi

for cmd in "marta status" "marta verify" "marta-doctor"; do
  if command -v "${cmd%% *}" >/dev/null 2>&1; then
    t0=$(now_ms)
    # shellcheck disable=SC2086
    $cmd >/dev/null 2>&1
    rc=$?
    t1=$(now_ms)
    echo "cmd: $cmd rc=$rc ms=$((t1 - t0))"
  else
    echo "cmd: $cmd skipped (missing)"
  fi
done

if [ -f "$ROOT/marta.journal.json" ] || ls "$ROOT"/*.journal.json >/dev/null 2>&1; then
  echo "journal_files: $(ls "$ROOT"/*.journal.json 2>/dev/null | wc -l)"
  echo "journal_bytes: $(cat "$ROOT"/*.journal.json 2>/dev/null | wc -c)"
fi
echo "queue_depth: $(grep -c . "$ROOT/queue.jsonl" 2>/dev/null || echo 0)"
