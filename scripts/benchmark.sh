#!/usr/bin/env bash
# Local performance/boot telemetry with optional baseline regression check.
# usage: benchmark.sh [--save-baseline FILE] [--check FILE]
set -u
ROOT=${MARTA_ROOT:-/var/lib/marta}
BIN=${MARTA_BIN:-}
if [ -z "$BIN" ]; then
  if command -v marta >/dev/null 2>&1; then BIN=marta
  elif [ -x ./tx/target/release/marta ]; then BIN=./tx/target/release/marta
  else BIN=""; fi
fi
DOCTOR=${MARTA_DOCTOR_BIN:-}
if [ -z "$DOCTOR" ]; then
  if command -v marta-doctor >/dev/null 2>&1; then DOCTOR=marta-doctor
  elif [ -x ./tx/target/release/doctor ]; then DOCTOR=./tx/target/release/doctor
  else DOCTOR=""; fi
fi
SAVE=""; CHECK=""
FACTOR=${MARTA_BENCH_FACTOR:-3}
SLACK=${MARTA_BENCH_SLACK_MS:-250}
while [ $# -gt 0 ]; do
  case "$1" in
    --save-baseline) SAVE=${2:-}; shift 2 ;;
    --check) CHECK=${2:-}; shift 2 ;;
    *) shift ;;
  esac
done
if [ -n "$CHECK" ] && [ -z "$SAVE" ]; then
  SAVE=$(mktemp "${TMPDIR:-/tmp}/marta-bench-metrics.XXXXXX")
  trap 'rm -f "$SAVE"' EXIT
fi
[ -n "$SAVE" ] && : > "$SAVE"
now_ms() { date +%s%3N 2>/dev/null || echo $(( $(date +%s) * 1000 )); }
metric() {
  echo "metric:$1=$2"
  if [ -n "$SAVE" ]; then echo "metric:$1=$2" >> "$SAVE"; fi
}
measure() {
  label=$1; shift
  t0=$(now_ms)
  "$@" >/dev/null 2>&1
  rc=$?
  t1=$(now_ms)
  ms=$((t1 - t0))
  echo "cmd: $label rc=$rc ms=$ms"
  metric "${label}_ms" "$ms"
}

echo "== Marta benchmark $(date -u +%Y-%m-%dT%H:%M:%SZ) =="
echo "root: $ROOT"
if [ -r /proc/uptime ]; then
  up=$(cut -d' ' -f1 /proc/uptime)
  echo "uptime_s: $up"; metric uptime_s "$up"
fi
if [ -r /proc/meminfo ]; then
  mem=$(awk '/MemAvailable:/ {print $2}' /proc/meminfo)
  echo "mem_available_kb: $mem"; metric mem_available_kb "$mem"
fi
if command -v systemd-analyze >/dev/null 2>&1; then
  boot_line=$(systemd-analyze 2>/dev/null | head -1)
  echo "boot: $boot_line"
  boot_s=$(printf '%s\n' "$boot_line" | sed -n 's/.*= \([0-9.]*\)s.*/\1/p' | head -1)
  if [ -n "$boot_s" ]; then
    boot_ms=$(awk -v s="$boot_s" 'BEGIN { printf "%.0f", s * 1000 }')
    metric boot_ms "$boot_ms"
  fi
fi
rss_kb() {
  ps -eo comm=,rss= 2>/dev/null | awk -v names="$1" '
    BEGIN { n = split(names, a, " "); for (i = 1; i <= n; i++) keep[a[i]] = 1 }
    ($1 in keep) { s += $2 }
    END { print s + 0 }'
}
for spec in "plasmashell:plasmashell" "kwin_wayland:kwin_wayland" \
            "google-chrome:google-chrome chrome" "thunderbird:thunderbird" \
            "libreoffice.bin:libreoffice.bin soffice.bin" "haruna:haruna"; do
  app=${spec%%:*}
  names=${spec#*:}
  r=$(rss_kb "$names")
  echo "rss_kb: $app=$r"
  metric "${app}_rss_kb" "$r"
done

if [ -n "$BIN" ]; then
  MARTA_ROOT="$ROOT" measure status "$BIN" status
  MARTA_ROOT="$ROOT" measure verify "$BIN" verify
  if [ -n "$DOCTOR" ]; then
    MARTA_ROOT="$ROOT" measure doctor "$DOCTOR" "$ROOT"
  fi
  TMPROOT=$(mktemp -d "${TMPDIR:-/tmp}/marta-bench.XXXXXX")
  MARTA_ROOT="$TMPROOT" measure transaction "$BIN" bind set bench ok
  rm -rf "$TMPROOT"
else
  echo "cmd: marta skipped (binary not found)"
fi

if command -v ollama >/dev/null 2>&1; then
  t0=$(now_ms); ollama list >/dev/null 2>&1; t1=$(now_ms)
  ms=$((t1 - t0)); echo "cmd: ollama_list ms=$ms"; metric ollama_list_ms "$ms"
  if [ "${MARTA_BENCH_MODEL:-0}" = "1" ]; then
    t0=$(now_ms)
    ollama run qwen2.5:0.5b "Reply with: ok" >/dev/null 2>&1
    t1=$(now_ms)
    ms=$((t1 - t0)); echo "cmd: model_turn ms=$ms"; metric model_turn_ms "$ms"
  fi
fi
if [ "${MARTA_BENCH_VOICE:-0}" = "1" ] && command -v marta-voice >/dev/null 2>&1; then
  t0=$(now_ms)
  marta-voice speak "Marta benchmark." >/dev/null 2>&1
  t1=$(now_ms)
  ms=$((t1 - t0)); echo "cmd: voice_speak ms=$ms"; metric voice_speak_ms "$ms"
fi

jbytes=$(cat "$ROOT"/*.journal.json 2>/dev/null | wc -c | tr -d ' ')
echo "journal_bytes: $jbytes"; metric journal_bytes "$jbytes"
qdepth=$(grep -c . "$ROOT/queue.jsonl" 2>/dev/null || true)
echo "queue_depth: ${qdepth:-0}"; metric queue_depth "${qdepth:-0}"

if [ -n "$CHECK" ] && [ -f "$CHECK" ]; then
  echo "== baseline check: $CHECK =="
  fail=0
  while IFS='=' read -r key base; do
    k=${key#metric:}
    unit=ms
    slack=$SLACK
    case "$k" in
      *_ms) ;;
      *_rss_kb) unit=KB; slack=0 ;;
      *) continue ;;
    esac
    case "$base" in ''|*[!0-9]*) continue ;; esac
    cur=$(grep "^metric:$k=" "$SAVE" 2>/dev/null | tail -1 | cut -d= -f2)
    [ -z "$cur" ] && continue
    if awk -v c="$cur" -v b="$base" -v f="$FACTOR" -v s="$slack" 'BEGIN { exit !(c <= b * f + s) }'; then
      echo "PASS  $k current=${cur}${unit} baseline=${base}${unit}"
    else
      echo "FAIL  regression: $k current=${cur}${unit} baseline=${base}${unit} (limit $(awk -v b="$base" -v f="$FACTOR" -v s="$slack" 'BEGIN{printf "%.0f", b*f+s}')${unit})"
      fail=1
    fi
  done < "$CHECK"
  [ "$fail" -eq 0 ] && echo "baseline: OK" || echo "baseline: REGRESSION"
  exit "$fail"
fi