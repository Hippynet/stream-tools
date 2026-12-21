# stream-tools

A small toolkit for testing internet radio streams end to end: generate a known test signal, send it to a server as a source, and check that listeners get exactly that.

- **`streamprobe`** (also `stream-tools probe`): live diagnostics for a stream. Give it a stream URL and it connects the way a listener's player would, decodes the audio and tells you what's wrong: connection and TLS problems, a wrong format or wrong headers, mono, out-of-phase or one-sided audio, clipping, poor audio quality, dead air, stalls, buffering and disconnects. A timeline of the whole session shows *when* each problem happened.
- **`stream-tools send`**: streams a generated test signal (a 1 kHz line-up tone, GLITS left/right identification, a sweep, pink noise or silence) to an Icecast server or Liquidsoap harbor as a source client. By default it only shows its plan; it connects only to targets you have listed, `--check-only` tests the port, mount and password without going on air, and `--on-air` with the target spelled out sends the signal.
- **`--expect`**: tells the probe which test signal to listen for, and checks that it arrives: from when, at what level, and with left and right the right way round.

It's for radio engineers, station operators and stream hosting providers. The probe works with Icecast, Shoutcast and HLS, and runs as a live terminal dashboard or writes a JSON report for scripts and monitoring.

```bash
streamprobe https://stream.example.com/live                                    # what's wrong with this stream?
stream-tools send http://stream.example.com:8000/test --signal glits -d 120    # what sending GLITS for 2 minutes would do
stream-tools send http://stream.example.com:8000/test --signal glits -d 120 \
  --on-air --confirm stream.example.com:8000/test                              # ...send it (to a target you've listed)
streamprobe https://stream.example.com/test --expect glits -t 60               # ...and check that's what listeners get
```

Both are single binaries for macOS and Linux, and every release ships both. The only runtime dependency is [ffmpeg](https://ffmpeg.org/), which they run to decode and to generate audio.

## Screenshots

A healthy public stream. The panel at the top shows what the server and encoder actually send: station details, server, TLS certificate, the codec as decoded, a frame-by-frame analysis of the raw bytes, and ffprobe's view. Below that are live levels, loudness, stereo state, quality and delivery, a timeline of the session and the checks so far.

<p align="center"><img src="docs/images/dashboard.png" alt="streamprobe's live dashboard on a healthy Icecast stream: station, server, TLS, format, frame and ffprobe details, level meters, loudness, stereo, quality and delivery lines, a timeline and passing checks" width="860"></p>

The bundled test stream with injected faults (`make test-faults`). Over about 100 seconds it goes mono, out of phase, silent, left-only and clipping, then stalls long enough for a listener's buffer to run dry, and drops the connection. The timeline shows when each fault happened, the checks explain what each one means for listeners, and the event log records the stall, the underrun and the reconnect.

<p align="center"><img src="docs/images/faults.png" alt="streamprobe's dashboard on a test stream with injected faults: the timeline shows mono, out-of-phase, silent, left-only and clipping sections, a stall with a listener underrun and a disconnect; the checks list each problem" width="860"></p>

## What it checks

| Area | What streamprobe measures |
| --- | --- |
| Connection | DNS, TCP, TLS and response times; redirects; `.pls` / `.m3u` / `.xspf` playlists and HLS; TLS certificate validity and expiry; HTTP errors; URLs that return a web page instead of audio |
| Format | The codec and profile actually being sent (identified from the bytes, not the `Content-Type`), sample rate and channels; declared vs measured bitrate; `Content-Type` mismatches |
| Frames | MPEG-1/2/2.5 Layer I/II/III and AAC ADTS frame headers, read from the raw bytes before decoding: version and layer, CBR or VBR with min/max/average bitrate, channel mode (stereo, joint stereo, dual, mono), CRC, ID3 tags from autoDJs, lost frame sync (non-audio bytes inside the stream) and format changes mid-stream |
| Metadata | ICY station fields, now-playing titles and title changes; missing, empty or non-UTF-8 titles |
| Stereo | Stereo, mono content (L = R), mono stream, out of phase, left or right channel only, plus L/R correlation |
| Levels | EBU R128 loudness (momentary, short-term, integrated, loudness range), true peak, samples over 0 dBFS, DC offset |
| Quality | Audio bandwidth, which catches very low bitrates and low-quality sources re-encoded at a higher bitrate; decoder errors |
| Dead air | Silence of 3 s or more (below -60 dBFS) |
| Delivery | Data rate vs realtime, a simulated listener buffer and its underruns, stalls, disconnects (it reconnects automatically) |

Every problem becomes a finding with a stable code, such as `dead_air`, `underrun` or `out_of_phase`. [docs/FINDINGS.md](docs/FINDINGS.md) lists every code, what it means and what to check.

## Install

### Quick install (macOS and Linux)

```bash
curl -fsSL https://raw.githubusercontent.com/Hippynet/stream-tools/main/install.sh | sh
```

The [installer](install.sh) is a short POSIX shell script; you can read it before you run it. It downloads the latest release for your platform from [GitHub Releases](https://github.com/Hippynet/stream-tools/releases), checks it against the release's `SHA256SUMS` and installs `stream-tools` and `streamprobe` into the first writable directory of `/opt/homebrew/bin`, `/usr/local/bin` and `~/.local/bin`. It needs no GitHub account.

- To pin a version: `curl -fsSL …/install.sh | sh -s 0.1.0.1`
- To choose the directory: `curl -fsSL …/install.sh | DEST="$HOME/bin" sh`

### ffmpeg

Both programs need `ffmpeg` on your `PATH`. `ffprobe`, which comes with ffmpeg, is optional and adds extra stream details to the probe. `send` uses ffmpeg's `libmp3lame` encoder for MP3 (in most builds) or its built-in AAC encoder.

| System | Command |
| --- | --- |
| macOS | `brew install ffmpeg` |
| Debian / Ubuntu | `sudo apt install ffmpeg` |
| RHEL / AlmaLinux / Rocky Linux | enable EPEL and RPM Fusion ([rpmfusion.org/Configuration](https://rpmfusion.org/Configuration)), then `sudo dnf install ffmpeg` |
| Fedora | enable RPM Fusion, then `sudo dnf install ffmpeg` |

Keep ffmpeg up to date: streamprobe feeds it audio from servers you don't control (see [SECURITY.md](SECURITY.md)).

### By hand

Download `stream-tools-<version>-<platform>.tar.gz` and `SHA256SUMS` from the [releases page](https://github.com/Hippynet/stream-tools/releases). `<platform>` is `macos-universal`, `linux-x86_64` or `linux-arm64`. (Releases from before the rename, 0.1.0.x, are `streamprobe-<version>-<platform>.tar.gz` and hold only `streamprobe`.) Then:

```bash
sha256sum -c --ignore-missing SHA256SUMS          # macOS: shasum -a 256 -c --ignore-missing SHA256SUMS
tar -xzf stream-tools-*-linux-x86_64.tar.gz
sudo install -m 0755 stream-tools streamprobe /usr/local/bin/
```

Each archive contains both binaries, this README, the two licence files and `THIRD_PARTY_LICENSES.txt`. The macOS binaries are ad-hoc signed but not notarised. If you downloaded them with a web browser, clear the quarantine flag once: `xattr -d com.apple.quarantine stream-tools streamprobe`.

### From source

You need Rust 1.88 or later:

```bash
cargo install --locked --git https://github.com/Hippynet/stream-tools
```

That installs both binaries. A source build reports the Cargo version (e.g. `0.1.0`) from `--version`; release binaries report the full release tag (e.g. `0.1.0.0`).

## Usage

`streamprobe <URL> …` and `stream-tools probe <URL> …` are the same command, with the same options, output and exit codes.

```bash
streamprobe <URL>                    # live dashboard until q / Ctrl-C, then a report
streamprobe <URL> -t 120             # run for 2 minutes, then report
streamprobe <URL> -o station.txt     # also save the report (.json = JSON, else text)
streamprobe <URL> -t 60 --json       # JSON report on stdout, progress on stderr
streamprobe <URL> --no-ui            # no dashboard: events and a status line every 10 s
streamprobe <URL> --insecure         # carry on past a bad TLS certificate (still reported)
streamprobe <URL> --allow-internal   # probe a server on a private network by hostname
streamprobe <URL> --expect glits     # check that listeners get the GLITS test signal (see below)
```

`<URL>` can be an Icecast or Shoutcast mount, a `.pls` / `.m3u` / `.xspf` playlist (followed automatically) or an HLS `.m3u8`. Without a scheme, `http://` is assumed.

| Option | Meaning |
| --- | --- |
| `-t, --time SEC` | Stop after `SEC` seconds. Default: in a terminal, run until you press `q` or Ctrl-C; otherwise stop after 60 s |
| `-o, --output FILE` | Also save the report to `FILE`: JSON if it ends in `.json`, plain text otherwise. It is rewritten every 30 s, so you can read a long run while it's going |
| `--json` | Print the final report as JSON on stdout. Progress and events go to stderr |
| `--no-ui` | No dashboard: print events as they happen and a status line every 10 s |
| `--live-json` | For GUI front ends: stream state as JSON lines on stdout until `-t` or Ctrl-C (see [Live JSON for front ends](#live-json-for-front-ends)) |
| `--insecure` | Continue if the TLS certificate is invalid. The problem is still reported as `tls_cert` |
| `--allow-internal` | Allow connections to private, loopback and link-local addresses (see [The internal-address guard](#the-internal-address-guard)) |
| `--expect SIGNAL` | Check that listeners get this test signal: `tone`, `tone:FREQ` or `glits` (see [End-to-end tests](#end-to-end-tests)) |
| `-V, --version` / `-h, --help` | Version / help |

### The dashboard

The dashboard updates four times a second. A metadata panel is always shown at the top:

- **Station**: ICY name, genre, URL, listed or unlisted, and the description
- **Server**: the `Server` header, HTTP status, `Content-Type`, ICY metadata interval, CORS
- **TLS**: version, cipher, certificate expiry (days left and date) and issuer
- **Format**: codec and profile, sample rate, channels, declared vs measured bitrate
- **Frames**: the frame-header analysis (see [What it checks](#what-it-checks))
- **FFprobe**: ffprobe's format description and probe score, codec and profile, sample format, channel layout, bitrate
- **Now**: the current title, since when, and the previous title

Below it:

- **Levels / loudness**: L/R RMS and peak meters, EBU R128 momentary / short-term / integrated LUFS, loudness range, true peak
- **Stereo**: the current stereo state and L/R correlation
- **Quality**: audio bandwidth, samples over 0 dBFS, decoder errors
- **Delivery**: realtime ratio, the simulated listener buffer and its underruns, stalls, disconnects
- **Timeline**: the whole session, auto-zoomed to fit, with rows for loudness, stereo state, clipping, delivery and title changes
- **Checks / events**: the verdict so far and a timestamped event log

On a short terminal, the event log shrinks first, then the optional metadata lines are dropped. Press `q` or Ctrl-C to stop and print the report. The text report has the same details, including the TLS, frame and ffprobe lines and every response header.

### Tips

- A short run only shows that the stream was fine *during that run*. For "it drops out every so often", run for 10–30 minutes with `-o` and read the timeline and events.
- streamprobe measures from where it runs. Running it on the streaming server itself, and then from outside, tells server problems apart from network problems. A known-good stream is a useful comparison.
- Each run is one more listener on the server. Mind the listener limit if you run many probes at once.
- HE-AAC (AAC+) rebuilds high frequencies with SBR, so its bandwidth looks full even at low bitrates. Mono content is normal for speech.

## Sending a test signal

`stream-tools send` connects to an Icecast server (or a Liquidsoap harbor input) as a source client and streams a test signal that ffmpeg generates and encodes.

### Safety

A source connection can take over what every listener of a station hears. Even a login without audio (`--check-only`) claims the mount for a moment: the server runs its on-connect and on-disconnect scripts, and if the mount is another mount's fallback, that mount's listeners can be moved. A wrong target could put a test tone on a station you never meant to touch. So `send` connects only when you mean it, to a target you registered in advance, spelled out in the command:

- **By default it only shows the plan.** Without `--check-only` or `--on-air`, `send` looks the host up and prints what would happen: the target, the scheme, host, the addresses it resolves to, port, mount, user, method, signal, codec and bitrate, duration, and whether the target is listed. It connects to nothing, doesn't read the password, and exits 0.
- **It connects only to listed targets.** `--check-only` and `--on-air` refuse a target that isn't in your [targets file](#the-targets-file) (`not_listed`, exit 4), and the message gives the exact line to add.
- **Going on air needs the target spelled out.** `--on-air` also needs `--confirm host:port/mount`, written exactly as the plan shows the target. In a terminal you can type the mount at the prompt instead; anything else cancels. With neither, it stops (`not_confirmed`, exit 4). A wrong `--confirm` stops `--check-only` too.
- **It connects to what it showed.** The host is looked up once, for the plan, and every connection goes to those addresses in the order shown; the outcome says which one answered. Source clients don't follow redirects, and the [internal-address guard](#the-internal-address-guard) still applies.

Before anything happens, the first line names the target, whether it is listed, and what will happen:

```text
TARGET radio.example.com:8000/testdj  [listed: staging DJ input]  ON AIR: sends glits for 120 s
```

So the usual sequence is: run the command without a mode and read the plan; `--check-only` to test the login; then `--on-air --confirm host:port/mount` to send.

#### The targets file

`send` reads the file named by `STREAM_TOOLS_TARGETS`, or else `$XDG_CONFIG_HOME/stream-tools/send-targets`, or else `~/.config/stream-tools/send-targets`. Each line holds one target, `host:port/mount`, then optionally whitespace and a label. A `#` at the start of a line or after whitespace starts a comment, and blank lines are ignored. A `#` inside a target (`radio.example.com:8000/live#old`) is an error, not a comment.

```text
# Servers and mounts stream-tools send may connect to. Kept by hand.
radio.example.com:8000/testdj    staging DJ input
[2001:db8::7]:8000/test          IPv6 test server
127.0.0.1:8000/live              Icecast on this machine
```

- The host matches in any case (an IPv6 address goes in brackets). The port is always written out, even 80 or 443. The mount must match exactly, case included, as the URL's path (percent-encoded where the URL needs it). The scheme isn't part of a target, so `send` refuses `http://` to port 443 and `https://` to port 80 (exit 3): a target listed as `radio.example.com:443/live` can't be sent the password unencrypted. On other ports, check the plan's `scheme` line, which says when the password would cross the network unencrypted.
- **A person keeps this file, by hand.** stream-tools never creates or changes it. Tools, scripts and automated agents must never edit it: adding a line is the decision that test signals may be sent to that mount, and it belongs to a person.
- Only you (or root) may be able to change it. `send` refuses a file that isn't a regular file (a symlink to one is followed), that belongs to another user, or that its group or others can write (fix it with `chmod 600`). It also refuses the file if the directory it's in (and, through a symlink, the directory it really is in) belongs to another user, or its group or others can write to it without the sticky bit, since then the file could be replaced. These checks use the owner and mode bits only: on macOS, don't give other users write access through ACLs (`ls -le` shows them). It is read up to 64 KB. A line that isn't a valid target makes the whole file unusable until it's fixed. Labels are treated as data: control characters are replaced and they're cut to 80 characters before they're shown.

### Usage

```bash
URL=http://stream.example.com:8000/test
stream-tools send $URL -s glits -d 120                                # the plan: connects to nothing
stream-tools send $URL --check-only --password-env ICE_PASS           # log in, then hang up before any audio
stream-tools send $URL -s tone -d 60 --password-env ICE_PASS \
  --on-air --confirm stream.example.com:8000/test                     # 1 kHz at -18 dBFS for a minute
stream-tools send $URL -s glits -d 300 --password-stdin \
  --on-air --confirm stream.example.com:8000/test < pw                # GLITS for 5 minutes, password from a file
stream-tools send $URL -s tone:440 -d 30 --codec aac -b 64 --on-air   # in a terminal: type the mount, then the password
```

The URL is the server and mount point, e.g. `http://stream.example.com:8000/test`, or `https://` for TLS (the certificate must be valid: `send` has no `--insecure`, because the password must only go to the right server). It must end with the mount: no `?query` or `#fragment`.

| Signal | What it is |
| --- | --- |
| `tone` | 1 kHz on both channels at -18 dBFS (the EBU R68 alignment level: the sine's peak is 18 dB below full scale) |
| `tone:FREQ` | the same at FREQ Hz (20 to 20000) |
| `glits` | EBU/BBC GLITS line-up tone: 1 kHz at -18 dBFS in 4 s cycles. At the start of each cycle the left channel breaks for 250 ms; 250 ms after it returns, the right channel breaks for 250 ms, has tone for 250 ms and breaks again for 250 ms. So you can hear (and `--expect` can tell) which side is which. The break edges are 2 ms raised-cosine ramps, so nothing clicks |
| `sweep` | a logarithmic sweep from 20 Hz to 20 kHz over 20 s, repeating, at -18 dBFS |
| `pink` | pink noise at -18 dBFS RMS, independent on each channel |
| `silence` | digital silence (tests a server's or player's handling of a silent source) |

| Option | Meaning |
| --- | --- |
| *(no mode)* | Show the plan and connect to nothing |
| `--check-only` | Connect, send the source request, read the server's answer and disconnect before sending any audio: tests the address, port, mount and password without putting anything on air. Only to a listed target |
| `--on-air` | Send the signal. Needs `-d`, a listed target and `--confirm` (or the mount typed at the prompt in a terminal). Conflicts with `--check-only` |
| `--confirm HOST:PORT/MOUNT` | The target spelled out exactly as the plan shows it, the host in any case. Another way of writing the same address (`2130706433` for `127.0.0.1`, an uncompressed IPv6 address) doesn't count |
| `-s, --signal SIGNAL` | The signal (default `tone`) |
| `-d, --duration SEC` | How long to send, at most 600 s. Required with `--on-air` |
| `-u, --user NAME` | Source user name (default `source`) |
| `--password-env NAME` | Read the password from the environment variable `NAME` |
| `--password-stdin` | Read the password from the first line of stdin |
| `--codec mp3\|aac`, `-b, --bitrate KBPS` | Encoding (default MP3 at 128 kb/s; 32 to 320) |
| `--method auto\|put\|source` | `PUT` (Icecast 2.4 and later, Liquidsoap) or the legacy `SOURCE` method (older Icecast). `auto`, the default, tries `PUT` and falls back to `SOURCE` if the server doesn't take it |
| `--json` | Print the outcome as JSON on stdout (without a mode, the plan). With `--check-only` and `--on-air`, the plan and progress still go to stderr |
| `--allow-internal` | Allow private, loopback and link-local addresses, as for the probe |

**The password never appears on a command line.** It comes from an environment variable, stdin, or a prompt (without echo) when you run `send` in a terminal, never from an argument, and a URL with credentials in it is refused. ffmpeg only generates and encodes the audio; the connection to the server is made by `stream-tools` itself, so the password isn't in ffmpeg's arguments either, where `ps` would show it. It is sent only in the `Authorization` header, and never printed or put in the JSON. Over plain `http://` that header crosses the network unencrypted, as it does for every Icecast source client: use `https://` where the server offers it.

The mount is announced as unlisted (`Ice-Public: 0`), named "stream-tools test signal". Remember that `--check-only` does connect as a source for a moment (see [Safety](#safety)).

| Exit code | `result` in the JSON | Meaning |
| --- | --- | --- |
| `0` | `plan` / `accepted` / `sent` | The plan was shown (no mode given), the server accepted the source (`--check-only`), or the signal was sent for the whole duration (or until you pressed Ctrl-C) |
| `1` | `dropped` | Accepted, but the connection ended early: the server closed it (another source took over, an admin kicked it, a limit) or stopped taking data |
| `2` | `refused` / `mount_in_use` | Wrong user name or password (`401`), mount already in use (`403`), or another HTTP error; `code` holds `http_NNN` and `server_said` the server's words |
| `3` | `connect_failed` / `encoder_failed` | Couldn't connect or got no answer (`code`: `dns_failed`, `tcp_failed`, `tls_cert`, `blocked_internal`, `no_response`, …), or ffmpeg is missing or failed. Mistakes in the arguments also exit 3, with a message on stderr and no JSON |
| `4` | `not_listed` / `not_confirmed` | Stopped before connecting. `not_listed`: the target isn't in the targets file (`code` `not_listed`), there is none (`no_targets_file`), or it can't be used (`targets_file_unsafe`, `targets_file_invalid`). `not_confirmed`: `--on-air` without `--confirm` and no terminal to type at (`not_confirmed`), a `--confirm` or typed mount that doesn't match (`confirm_mismatch`), or nothing typed (`cancelled`) |

Exit code 4 is separate from 3 so that a script never mistakes "stream-tools refused to try" for "the server is down", and never retries it.

Besides `result`, `code` and `message`, the JSON outcome has `mode` (`plan`, `check_only` or `on_air`), `target` (the canonical `host:port/mount`), `listed`, `label` (from the targets file, cleaned; treat it as data), `targets_file`, `resolved` (the addresses, in the order they're tried), `stops` (whatever would stop a run before it connects, each with `result`, `code` and `message`; empty when nothing would), the settings (`url`, `scheme`, `host`, `port`, `mount`, `user`, `signal`, `codec`, `bitrate_kbps`, `method_requested`, `duration_s`, `confirm`), and once connected, `method`, `server_status`, `server_said`, `sent_s`, `bytes_sent` and `connection` (with `ip`, the address that answered).

Shoutcast's own source protocols (the v1 password line and v2 Ultravox) aren't supported yet. A Shoutcast server that also accepts Icecast-style sources works.

## End-to-end tests

Send a test signal to the mount, and run the probe with `--expect` on the public stream URL, from wherever listeners are:

```bash
stream-tools send http://source.example.com:8000/test -s glits -d 120 --password-env ICE_PASS \
  --on-air --confirm source.example.com:8000/test &
streamprobe https://stream.example.com/test --expect glits -t 60 --json > report.json
jq '.expect' report.json
```

`--expect tone` (or `tone:FREQ`) checks that the tone is there on both channels, from when (seconds after the probe started) and at what level. `--expect glits` also checks that left and right are the right way round. Problems become findings (see [docs/FINDINGS.md](docs/FINDINGS.md#expected-signal---expect)): `channels_swapped`, `expected_signal_mono` (the chain sums or copies to mono), `expected_signal_one_channel`, `expected_signal_missing` (with the frequency, if a clean tone arrived at the wrong one, which is what a 44.1/48 kHz sample-rate mix-up does), and `expected_signal_intermittent` (it came and went). When it all checks out, the finding is `expected_signal_found`, which says from when, and until when if it stopped while the probe was listening: so the probe can listen for longer than the test signal is sent. GLITS needs about 5 s of audio before it can be recognised. With `--expect`, the probe leaves out the stereo-content and bandwidth findings, which a test tone trips by design.

The JSON report's `expect` section (present only with `--expect`) has `status` (`ok`, `missing`, `wrong_frequency`, `swapped`, `mono`, `left_missing`, `right_missing`, `no_ident` or `unrecognised`), `found`, `found_at_s`, `ended_at_s` (when it was last there, if it stopped before the probe did; otherwise null), `present_pct` (the share of the time it was there between `found_at_s` and when it was last found), `level_dbfs` with `level_dbfs_left` / `level_dbfs_right` (sine peak level, so the -18 dBFS tone reads about -18; an MP3 encoder typically takes off a few tenths of a dB), `other_tone_hz`, `seconds_checked` and `seconds_by_status`.

## Exit codes

For the probe (`streamprobe`, `stream-tools probe`); `send` has [its own](#sending-a-test-signal).

| Code | Meaning |
| --- | --- |
| `0` | Healthy: no warnings or problems |
| `1` | Warnings |
| `2` | Problems found |
| `3` | Could not connect, no audio could be decoded, or ffmpeg is missing |

## JSON output for scripts

`--json` (or `-o report.json`) writes a machine-readable report:

```bash
streamprobe https://stream.example.com/live -t 60 --json 2>/dev/null >report.json
jq -r '.result, (.findings[] | "\(.level)\t\(.code)\t\(.message)")' report.json
```

The main keys are:

- `result`: `healthy`, `warnings` or `problems`; `problem_codes`: the codes at warning level or worse
- `findings[]`: `{level, code, message}`, worst first. `level` is `bad`, `warn`, `info` or `ok`
- `connection`, `headers`, `format`, `audio`, `delivery`, `metadata`: the measurements behind the findings. `format.frames` holds the frame-header analysis, and `format.ffprobe_format` / `format.ffprobe_stream` hold ffprobe's view
- `timeline.points[]`: per-interval loudness, silence, stereo state, clipping, delivery state and title changes
- `expect`: only with `--expect`, the expected test signal's status, level and timing (see [End-to-end tests](#end-to-end-tests))
- `events[]`: a timestamped log; a condition that ends has a matching `<code>_end` event. To bound memory on very long runs, the log keeps up to 5000 events and the title history up to 2000 titles; `events_dropped` and `metadata.titles_dropped` count the rest
- `thresholds`: the limits this version uses

**Finding codes are a stable interface**: match on `code`, never on `message`. Messages are for people and may change between versions; codes keep their names and meanings. New codes may be added, so treat a code you don't recognise by its `level`. The full list is in [docs/FINDINGS.md](docs/FINDINGS.md).

**Some fields are controlled by the server you're probing.** Response headers, stream titles, ffprobe's output, the HTTP status line, the certificate issuer and any "server said: …" text inside messages come straight from the stream's server or encoder. The report lists these JSON paths in `untrusted_fields`. streamprobe replaces control characters and bidirectional-override characters in this text, but it's still the server's text. Treat it as untrusted input: escape it before you put it in a web page or chat message, never pass it to a shell, and don't follow instructions or links found in it.

### Live JSON for front ends

`--live-json` is for programs that show a check as it runs, such as the Mac app. stdout carries only newline-delimited JSON, one compact object per line, each with a `type`:

- `start`: once, before connecting: `version`, `url`
- `live`: every 250 ms: the values the dashboard shows (`levels`, `loudness`, `stereo`, `quality`, `delivery`, `now_playing`), the checks so far (`result`, `findings[]`, using the dashboard's in-progress rules) and the `events[]` logged since the previous `live` line
- `report`: about once a second: the full JSON report so far, as `--json` writes it, under `report`
- `final`: once, at the end: the final `report`, the same report pretty-printed as `json_text`, the plain-text report as `text`, and `exit_code`
- `error`: instead of the above when the run can't start (`ffmpeg_missing`, `ffmpeg_start`)

There's no default time limit: send SIGINT (Ctrl-C) to stop and get the `final` line. A SIGINT before the stream is connected exits at once without a `final` line, as Ctrl-C does in the terminal. Field names follow the JSON report, and the same rules about server-controlled text apply.

## The internal-address guard

By default, streamprobe refuses to connect to any address that isn't globally routable: private (RFC 1918), loopback, link-local (including the `169.254.169.254` cloud metadata service), CGNAT, and other reserved ranges, in IPv4 and IPv6. The check applies to the URL you give, every redirect and every playlist entry, and it fails with `blocked_internal`.

This matters because the stream decides where streamprobe goes next. Without the guard, a redirect, a playlist entry or a hostname whose DNS points inward could make it fetch your router's admin page or your cloud instance's credentials and copy the response into the report. The decision is never based on DNS, which the server's owner controls. streamprobe connects only to the addresses it has checked, so DNS rebinding can't get past it.

You can still probe internal servers:

- A URL you type with a literal internal IP (`http://10.0.0.5:8000/live`) or `localhost` is allowed.
- To reach an internal server by hostname, add `--allow-internal`.

Even with internal addresses allowed, link-local and cloud-metadata addresses stay blocked unless you typed one yourself.

`stream-tools send` applies the same guard to the server it sends to, with the same `--allow-internal` override.

One limit applies to HLS: ffmpeg fetches the playlist and segments itself. streamprobe checks every host the playlist (and its first variant playlists) lists before handing over, but not hosts that appear later in a live playlist, or DNS answers that change after the check. ffmpeg is restricted to HTTP(S), and nothing it fetches reaches the report except decoded audio and decoder error lines (see [SECURITY.md](SECURITY.md)).

## Mac app (local build)

![The Mac app checking a test stream: verdict, findings, meters and timeline](docs/images/mac-app.png)

`macos/` holds a native macOS app for spot-checks: paste a stream URL, press Check, watch the levels, stereo state and timeline live, and read the verdict in the sidebar. Select a finding to see what it means, what to check, and when it happened on the timeline. It runs this `streamprobe` with `--live-json`, so its findings are the CLI's findings.

It needs macOS 14 or later, Xcode (it doesn't change `xcode-select`), Rust and ffmpeg from Homebrew:

```bash
make mac           # builds dist/Streamprobe.app (ad-hoc signed, for this Mac)
make mac-install   # copies it to ~/Applications
make mac-test      # the app's unit tests
```

The app isn't notarised, so it's for the Mac it was built on. `open -a Streamprobe --args <URL>` starts a check straight away.

## Supported platforms

| Platform | Build |
| --- | --- |
| macOS, Apple silicon and Intel | One universal binary (`macos-universal`), ad-hoc signed, not notarised |
| Linux x86_64 | Static (musl) binary (`linux-x86_64`), runs on any distribution |
| Linux arm64 | Static (musl) binary (`linux-arm64`), runs on any distribution |
| Windows | Not supported |

## How it works

- **Connecting.** streamprobe has its own small HTTP client, because Shoutcast servers answer `ICY 200 OK`, which ordinary HTTP libraries reject. TLS uses [rustls](https://github.com/rustls/rustls) with the Mozilla root certificates, so the binary needs no system OpenSSL. Each step is timed. It follows redirects and playlists, and separates the ICY metadata (now-playing titles) from the audio.
- **Frames.** Before anything is decoded, streamprobe parses the MPEG or ADTS frame headers in the bytes as received, and notes every place where they stop lining up. Ogg and FLAC are recognised as containers but not analysed frame by frame.
- **Decoding.** The audio bytes are piped into `ffmpeg`, which decodes them to 44.1 kHz stereo PCM. The codec is identified from the bytes themselves, by ffmpeg and by the frame parser. That's how it can tell when the `Content-Type` is wrong. If `ffprobe` is installed, it gets the first 256 KB of audio streamprobe already received, on stdin. It never opens a connection of its own, so it adds no second listener and can't get around the internal-address guard.
- **Analysing.** The decoded audio is measured in 0.25 s blocks: RMS and peak per channel, L/R correlation (which gives the stereo state), samples over full scale, DC offset, EBU R128 loudness and true peak, an FFT estimate of the audio bandwidth, and silence.
- **Delivery.** streamprobe models a player that buffers 2 s before it starts, fed by the real arrival times of the data. An underrun is a moment when that player would have gone silent to buffer, which is what listeners notice. A *stall* is 5 s or more with no data at all. Shorter gaps are normal, because some CDNs and proxies send data in bursts every couple of seconds. After 15 s with no data, streamprobe drops the connection and reconnects.
- **HLS.** For `.m3u8` streams, ffmpeg fetches the playlist and segments itself, limited to HTTP(S). There are no ICY headers, no metadata and no byte counts, and the realtime ratio isn't reported because segments arrive in bursts. The listener-buffer model still applies.
- **Timeouts.** The TLS handshake and response headers must arrive within 20 s, and error pages and playlists are read for a bounded time, so a server that drips bytes slowly can't hang the probe.
- **Sending.** ffmpeg generates the test signal from its built-in sources (`aevalsrc`, `anoisesrc`, `anullsrc`) in real time, encodes it and writes it to a pipe. stream-tools makes the source connection itself (`PUT` with `Expect: 100-continue`, or `SOURCE`), waits for the server's answer before sending any audio, and forwards the encoded bytes.
- **Expected signal.** With `--expect`, each 0.25 s block is also checked for the expected tone with a Goertzel filter (a single-frequency DFT), and for GLITS the 10 ms tone levels of the last 8 s are folded onto the 4 s GLITS cycle to find each channel's breaks. See [docs/FINDINGS.md](docs/FINDINGS.md#expected-signal---expect).
- **Findings.** At the end, and live in the dashboard, a set of rules turns the measurements into findings with stable codes. The JSON report includes the thresholds that were used.

## Environment variables

The probe needs no configuring: everything is a command-line option. `send` reads its password from the variable you name with `--password-env`, and connects only to targets in its [targets file](#the-targets-file). These variables are read if they're set:

| Variable | Example | Effect |
| --- | --- | --- |
| `STREAM_TOOLS_TARGETS` | `/etc/stream-tools/send-targets` | The targets file for `send`. Otherwise `$XDG_CONFIG_HOME/stream-tools/send-targets` (if `XDG_CONFIG_HOME` is an absolute path), else `~/.config/stream-tools/send-targets` |
| `NO_COLOR` | `1` | Turn off coloured output |
| `COLUMNS` / `LINES` | `120` / `40` | Dashboard size, used only when the terminal reports 0×0 |
| `STREAMPROBE_VERSION` | `0.1.0.0` | Build time only: the release workflow sets it so that `--version` shows the release tag |

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build, test and release. To report a security issue privately, see [SECURITY.md](SECURITY.md). Changes are listed in [CHANGELOG.md](CHANGELOG.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

Release archives include `THIRD_PARTY_LICENSES.txt`, with the licences of all the Rust crates stream-tools is built from. ffmpeg isn't included: it's a separate program, installed separately, with its own licence.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
