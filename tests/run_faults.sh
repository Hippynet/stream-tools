#!/bin/sh
# End-to-end check: serve synthetic streams with known faults from a fake
# Icecast server and assert streamprobe reports each one; send test signals
# to it with stream-tools send, which it relays, and check them with
# probe --expect; check that send's plans and refusals connect to nothing.
# ~2 minutes.
# Needs ffmpeg (fixtures, encoding + decoding) and python3 (the fake server).
set -eu
cd "$(dirname "$0")/.."
BIN=${BIN:-target/release/streamprobe}
TOOLS=${TOOLS:-target/release/stream-tools}
PORT=${PORT:-18765}
TRIP=$((PORT + 1)) # the fake server's tripwire: counts every connection
ICE_PASS=hackme # the fake server's source password
export ICE_PASS
[ -f tests/fixtures/hls/seg000.ts ] || sh tests/make_fixtures.sh >/dev/null
out=$(mktemp -d)
fail=0

# The targets send may connect to. In real use a person keeps this file;
# here it's a temporary one, private as send requires.
targets="$out/send-targets"
{
  echo "# stream-tools e2e: the fake server"
  for m in live live-swapped live-mono live-tone live-check live-legacy; do
    echo "127.0.0.1:$PORT/$m   fake server $m"
  done
  echo "127.0.0.1:9/live   a closed port"
  echo "127.0.0.1:$TRIP/live-plan   the tripwire (only plans and refusals point here)"
} >"$targets"
chmod 600 "$targets"
STREAM_TOOLS_TARGETS=$targets
export STREAM_TOOLS_TARGETS

python3 tests/fake_icecast.py tests/fixtures "$PORT" >"$out/server.log" 2>&1 &
srv=$!
trap 'kill $srv 2>/dev/null; if [ "$fail" = 0 ]; then rm -rf "$out"; else echo "outputs kept in $out"; fi' EXIT
sleep 0.5

# The /faults stream is "live" from server start, so start it immediately.
pids=""
"$BIN" "http://127.0.0.1:$PORT/faults" -t 112 --json >"$out/faults.json" 2>/dev/null & pids="$pids $!"
for m in upscaled mono wrongtype listen.pls badmeta hls/live.m3u8 garbage; do
  "$BIN" "http://127.0.0.1:$PORT/$m" -t 25 --json >"$out/$(echo "$m" | tr / _).json" 2>/dev/null & pids="$pids $!"
done
"$BIN" "http://127.0.0.1:$PORT/missing" -t 5 --json >"$out/missing.json" 2>/dev/null & pids="$pids $!"
"$BIN" "http://127.0.0.1:$PORT/page" -t 5 --json >"$out/page.json" 2>/dev/null & pids="$pids $!"

# send -> relay -> probe --expect. The server relays /live-swapped with left
# and right swapped, and /live-mono summed to mono.
for m in live live-swapped live-mono; do
  "$TOOLS" send "http://127.0.0.1:$PORT/$m" -s glits -d 40 --password-env ICE_PASS \
    --on-air --confirm "127.0.0.1:$PORT/$m" --json >"$out/send_$m.json" 2>/dev/null & pids="$pids $!"
done
"$TOOLS" send "http://127.0.0.1:$PORT/live-tone" -s tone -d 40 --password-env ICE_PASS \
  --on-air --confirm "127.0.0.1:$PORT/live-tone" --json >"$out/send_live-tone.json" 2>/dev/null & pids="$pids $!"
sleep 2
for m in live live-swapped live-mono; do
  "$BIN" "http://127.0.0.1:$PORT/$m" --expect glits -t 25 --json >"$out/expect_$m.json" 2>/dev/null & pids="$pids $!"
done
"$TOOLS" probe "http://127.0.0.1:$PORT/live-tone" --expect tone -t 25 --json >"$out/expect_tone.json" 2>/dev/null & pids="$pids $!"
"$TOOLS" probe "http://127.0.0.1:$PORT/live-tone" --expect tone:440 -t 25 --json >"$out/expect_tone440.json" 2>/dev/null & pids="$pids $!"
"$BIN" "http://127.0.0.1:$PORT/upscaled" --expect glits -t 25 --json >"$out/expect_music.json" 2>/dev/null & pids="$pids $!"

sendrc() { # name expected-exit send-arguments...: run send (no terminal), check the exit code
  name=$1 want=$2
  shift 2
  rc=0
  "$TOOLS" send "$@" --json >"$out/$name.json" 2>/dev/null </dev/null || rc=$?
  if [ "$rc" = "$want" ]; then echo "ok    $name: exit $rc"; else echo "FAIL  $name: exit $rc, expected $want"; fail=1; fi
}
# Plans and refusals: nothing may connect. Exit 4 is "stopped before connecting".
sendrc plan 0 "http://127.0.0.1:$TRIP/live-plan" -s glits -d 30 --password-env ICE_PASS
sendrc plan_unlisted 0 "http://127.0.0.1:$TRIP/live-unlisted" --password-env ICE_PASS
sendrc unlisted_check 4 "http://127.0.0.1:$PORT/live-unlisted" --check-only --password-env ICE_PASS
sendrc unlisted_on_air 4 "http://127.0.0.1:$PORT/live-unlisted" -d 5 --on-air \
  --confirm "127.0.0.1:$PORT/live-unlisted" --password-env ICE_PASS
sendrc unlisted_trip 4 "http://127.0.0.1:$TRIP/live-unlisted" -d 5 --on-air \
  --confirm "127.0.0.1:$TRIP/live-unlisted" --password-env ICE_PASS
sendrc not_confirmed 4 "http://127.0.0.1:$TRIP/live-plan" -d 5 --on-air --password-env ICE_PASS
sendrc confirm_mismatch 4 "http://127.0.0.1:$TRIP/live-plan" -d 5 --on-air \
  --confirm "127.0.0.1:$TRIP/Live-Plan" --password-env ICE_PASS
cp "$targets" "$out/open-targets"
chmod 666 "$out/open-targets"
STREAM_TOOLS_TARGETS="$out/open-targets"
sendrc unsafe_targets 4 "http://127.0.0.1:$TRIP/live-plan" --check-only --password-env ICE_PASS
STREAM_TOOLS_TARGETS=$targets
admin() { # path file: fetch one of the fake server's /admin pages
  python3 - "http://127.0.0.1:$PORT$1" >"$out/$2.json" <<'PY'
import sys, urllib.request
print(urllib.request.urlopen(sys.argv[1], timeout=10).read().decode())
PY
}
admin /admin/tripwire tripwire
# ...and the tripwire does notice a connection: a listed target, --check-only
sendrc trip_listed 3 "http://127.0.0.1:$TRIP/live-plan" --check-only --password-env ICE_PASS
admin /admin/tripwire tripwire_after

# --check-only, while /live is in use: exit codes and outcomes
check() { # name expected-exit send-arguments...
  name=$1 want=$2
  shift 2
  sendrc "$name" "$want" "$@" --check-only
}
check check_ok 0 "http://127.0.0.1:$PORT/live-check" --password-env ICE_PASS
WRONG_PASS=nope
export WRONG_PASS
check check_wrong_password 2 "http://127.0.0.1:$PORT/live-check" --password-env WRONG_PASS
check check_in_use 2 "http://127.0.0.1:$PORT/live" --password-env ICE_PASS
check check_legacy 0 "http://127.0.0.1:$PORT/live-legacy" --password-env ICE_PASS
check check_closed_port 3 "http://127.0.0.1:9/live" --password-env ICE_PASS
admin /admin/sources sources

echo "running (about 2 minutes)..."
for p in $pids; do wait "$p" || true; done  # non-zero exits are expected: these streams are faulty

expect() { # file code...: every code must appear as a finding or an event
  f=$1; shift
  for code in "$@"; do
    if python3 - "$out/$f.json" "$code" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
codes = {x["code"] for x in d["findings"]} | {x["code"] for x in d["events"]}
sys.exit(0 if sys.argv[2] in codes else 1)
PY
    then echo "ok    $f: $code"; else echo "FAIL  $f: $code"; fail=1; fi
  done
}
absent() { # file code...: none of these codes may appear
  f=$1; shift
  for code in "$@"; do
    if python3 - "$out/$f.json" "$code" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
codes = {x["code"] for x in d["findings"]} | {x["code"] for x in d["events"]}
sys.exit(1 if sys.argv[2] in codes else 0)
PY
    then echo "ok    $f: no $code"; else echo "FAIL  $f: unexpected $code"; fail=1; fi
  done
}
expect faults mono_content out_of_phase dead_air left_only clipping stall underrun disconnect
expect upscaled low_bandwidth
expect mono mono_stream
expect wrongtype content_type_mismatch
expect badmeta frame_sync
expect hls_live.m3u8 stereo
expect garbage no_audio
# clean streams must not trip the byte-level checks
absent faults frame_sync format_change
absent upscaled frame_sync decode_errors
absent mono frame_sync decode_errors
absent hls_live.m3u8 decode_errors
expect listen.pls playlist
expect missing http_404
expect page not_audio

jcheck() { # file label python-expression (d = the file's JSON): must be true
  f=$1 label=$2
  if python3 - "$out/$f.json" "$3" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
sys.exit(0 if eval(sys.argv[2]) else 1)
PY
  then echo "ok    $f: $label"; else echo "FAIL  $f: $label"; fail=1; fi
}
# send: the whole duration went out, to the listed target at the planned address
for m in live live-swapped live-mono live-tone; do
  jcheck "send_$m" "sent for 40 s" 'd["result"] == "sent" and d["sent_s"] > 35 and d["method"] == "PUT"'
  jcheck "send_$m" "on air to the listed target" 'd["mode"] == "on_air" and d["listed"] and d["label"].startswith("fake server") and d["connection"]["ip"] == d["resolved"][0] == "127.0.0.1"'
done
# --expect: found, swapped, mono, wrong frequency, and no false alarms
expect expect_live expected_signal_found
absent expect_live channels_swapped expected_signal_mono expected_signal_missing mono_content low_bandwidth
jcheck expect_live "GLITS ok at about -18 dBFS" 'd["expect"]["status"] == "ok" and abs(d["expect"]["level_dbfs"] + 18) < 1.5'
expect expect_live-swapped channels_swapped
absent expect_live-swapped expected_signal_found
expect expect_live-mono expected_signal_mono
absent expect_live-mono expected_signal_found channels_swapped
expect expect_tone expected_signal_found
jcheck expect_tone "found early" 'd["expect"]["found_at_s"] < 10'
expect expect_tone440 expected_signal_missing
jcheck expect_tone440 "names the 1 kHz tone" 'd["expect"]["status"] == "wrong_frequency" and abs(d["expect"]["other_tone_hz"] - 1000) < 5'
expect expect_music expected_signal_missing
absent expect_music expected_signal_found channels_swapped expected_signal_mono
# --check-only: outcomes, and not a byte of audio sent
jcheck check_ok "accepted" 'd["result"] == "accepted" and d["server_status"].endswith("100 Continue")'
jcheck check_wrong_password "refused" 'd["result"] == "refused" and d["code"] == "http_401"'
jcheck check_in_use "mount in use" 'd["result"] == "mount_in_use"'
jcheck check_legacy "fell back to SOURCE" 'd["result"] == "accepted" and d["method"] == "SOURCE"'
jcheck check_closed_port "could not connect" 'd["result"] == "connect_failed"'
jcheck sources "check-only sent no audio" 'd["/live-check"]["bytes"] == 0 and d["/live-check"]["connections"] == 2 and d["/live-legacy"]["methods"] == ["PUT", "SOURCE"]'
# plans and refusals: the right outcome, and no connection
jcheck plan "plan only" 'd["result"] == "plan" and d["mode"] == "plan" and d["listed"] and d["target"].endswith("/live-plan") and d["resolved"] == ["127.0.0.1"] and d["stops"] == [] and d["duration_s"] == 30'
jcheck plan_unlisted "the plan says not listed" 'd["result"] == "plan" and not d["listed"] and d["stops"][0]["code"] == "not_listed"'
jcheck unlisted_check "not listed, with the line to add" 'd["result"] == "not_listed" and d["code"] == "not_listed" and d["message"].endswith(": " + d["target"])'
jcheck unlisted_on_air "not listed" 'd["result"] == "not_listed" and d["mode"] == "on_air"'
jcheck unlisted_trip "not listed" 'd["result"] == "not_listed"'
jcheck not_confirmed "--on-air needs --confirm" 'd["result"] == "not_confirmed" and d["code"] == "not_confirmed"'
jcheck confirm_mismatch "--confirm must match exactly" 'd["result"] == "not_confirmed" and d["code"] == "confirm_mismatch"'
jcheck unsafe_targets "a targets file others can write is refused" 'd["result"] == "not_listed" and d["code"] == "targets_file_unsafe"'
jcheck sources "an unlisted mount never saw a source" '"/live-unlisted" not in d'
jcheck tripwire "plans and refusals connected to nothing" 'd["connections"] == 0'
jcheck tripwire_after "the tripwire counts connections" 'd["connections"] >= 1'
exit $fail
