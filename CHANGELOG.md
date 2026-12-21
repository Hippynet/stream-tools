# Changelog

All notable changes to streamprobe are recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions are release tags of the form `MAJOR.MINOR.PATCH.BUILD` (see [CONTRIBUTING.md](CONTRIBUTING.md#releases)).

## [Unreleased]

### Added

- `stream-tools`, a second binary with subcommands: `stream-tools probe` is `streamprobe` (same options, output, JSON and exit codes), and `streamprobe` stays as it is. Release archives (now `stream-tools-<version>-<platform>.tar.gz`) and the installer ship both.
- `stream-tools send`: streams a generated test signal to an Icecast server (or Liquidsoap harbor) as a source client, for end-to-end tests. Signals: `tone` (1 kHz at -18 dBFS, or `tone:FREQ`), `glits` (EBU/BBC left/right identification), `sweep`, `pink` and `silence`, encoded by ffmpeg to MP3 or AAC. The source connection is made by stream-tools itself (`PUT`, falling back to `SOURCE`), so the password, read from an environment variable, stdin or a prompt, never appears on a command line. JSON output with `--json`; exit codes 0 plan shown / accepted / sent, 1 ended early, 2 refused, 3 could not connect, 4 stopped before connecting.
- Safety for `send`, since a source connection can take over what a station's listeners hear:
  - By default `send` only prints its plan (target, resolved addresses, port, mount, user, method, signal, codec, bitrate, duration, and whether the target is listed) and connects to nothing. `--check-only` logs in and disconnects before any audio; `--on-air` sends the signal and needs `-d`.
  - `--check-only` and `--on-air` connect only to targets listed in a targets file that a person keeps by hand (`STREAM_TOOLS_TARGETS`, or `~/.config/stream-tools/send-targets`): one `host:port/mount` per line, with an optional label. The file and its directory must belong to you or root and not be writable by others. Anything else stops with `not_listed` and the exact line to add. `http://` to port 443 and `https://` to port 80 are refused.
  - `--on-air` also needs the target spelled out: `--confirm host:port/mount`, or the mount typed at the prompt in a terminal. Otherwise it stops with `not_confirmed`.
  - The host is looked up once, and every connection goes to the addresses the plan showed.
  - The first line of output names the target, whether it is listed, and the mode. The JSON outcome has `mode`, `target`, `label`, `listed`, `targets_file`, `resolved` and `stops`.
- A native macOS app for spot-checking a stream (`macos/`, built with `make mac`): paste a URL and watch the verdict, findings, meters, timeline, details and events live, then save the report. It can expect a test signal (a 1 kHz tone or GLITS) and show whether it arrives, and it keeps the streams you checked lately one click away. It runs `streamprobe` and adds no diagnostics of its own. See [macos/README.md](macos/README.md).
- `--live-json` for the probe: newline-delimited JSON on stdout (`start`, `live` every 250 ms, `report` about once a second, `final`, `error`) for graphical front ends such as the Mac app. It runs until `-t` or Ctrl-C, and stops if nothing reads its output. With `--expect`, the `live` lines carry the `expect` section too. Without the flag, nothing changes.
- `--expect SIGNAL` for the probe (`tone`, `tone:FREQ` or `glits`): checks that the test signal is what listeners actually get, from when and at what level, and for GLITS whether left and right are the right way round (`ok`, `swapped`, `mono`, one channel missing). A signal that arrives once and stops while the probe listens is reported as found from when to when (`ended_at_s`); `expected_signal_intermittent` is for a signal that comes and goes. New `expect` section in the JSON report and new finding codes `expected_signal_found`, `expected_signal_missing`, `channels_swapped`, `expected_signal_mono`, `expected_signal_one_channel` and `expected_signal_intermittent` (see [docs/FINDINGS.md](docs/FINDINGS.md)). Without `--expect`, the report is unchanged.

### Changed

- Dependencies updated, clearing RustSec advisories in `url` and `serde_json`; `chrono`, which is no longer maintained, is replaced by `jiff`. Reports keep the same formats.
- The project is now called **stream-tools** (the repository moved from `Hippynet/stream-quality-probe` to `Hippynet/stream-tools`; GitHub redirects the old URLs). `streamprobe` keeps working exactly as before.

## [0.1.0.1] - 2026-11-06

The first public release. (`0.1.0.0` was tagged but never released: the release workflow's Linux smoke test misread a static binary's `ldd` exit status. Same code, fixed release workflow.)

### Added

- Live terminal dashboard with an always-visible metadata panel (station, server, TLS, format, frames, ffprobe, now playing), levels, loudness, stereo state, quality, delivery, an auto-zoomed session timeline and an event log. It adapts to the terminal size. `--no-ui` prints events and periodic status lines instead.
- Text and JSON reports (`--json`, `-o FILE`; the file is rewritten every 30 s during a run) with stable finding codes, documented in [docs/FINDINGS.md](docs/FINDINGS.md). The text report includes every response header. The JSON report lists its server-controlled fields in `untrusted_fields`.
- Exit codes for scripts: `0` healthy, `1` warnings, `2` problems, `3` could not connect or no audio.
- Connection checks: DNS, TCP, TLS and response timings; TLS version and cipher; redirects; `.pls`, `.m3u` and `.xspf` playlists; HLS; certificate validity, expiry date and issuer; HTTP errors; URLs that return a web page instead of audio. `--insecure` continues past an invalid certificate and still reports it.
- Format checks: the codec and profile identified from the audio bytes, `Content-Type` mismatches, declared vs measured bitrate and low sample rates.
- Frame-header analysis of the raw bytes before decoding, for MPEG-1/2/2.5 Layer I/II/III and AAC ADTS: version and layer, CBR or VBR with min/max/average bitrate, sample rate, channel mode, CRC and emphasis, and ID3 tags from autoDJs (`format.frames` in the JSON). It reports lost frame sync (`frame_sync`) and format changes mid-stream (`format_change`).
- ffprobe details (format, probe score, codec, profile, sample format, layout, bitrate), taken from the first 256 KB of audio streamprobe already received, so ffprobe never opens a second connection.
- ICY metadata: station fields, now-playing titles and their history; missing, empty and non-UTF-8 titles.
- Audio analysis: stereo, mono content, mono stream, out of phase, left or right channel only; EBU R128 loudness and true peak; samples over 0 dBFS; DC offset; an audio-bandwidth estimate that catches low-quality sources re-encoded at a higher bitrate; dead air.
- Delivery analysis: a simulated listener buffer and its underruns, stalls, slow delivery, disconnects with automatic reconnection, and decoder errors.
- An internal-address guard: connections to private, loopback, link-local and other non-global addresses are refused (`blocked_internal`) unless you pass `--allow-internal` or type a literal internal IP or `localhost`.
- Hardening against hostile servers: control and bidirectional-override characters in server text are replaced before display or reporting; the TLS handshake and response headers must arrive within 20 s; error pages and playlists are read for a bounded time; the event log (5000) and title history (2000) are capped; ffmpeg and ffprobe are limited to HTTP(S) protocols.
- Release binaries for macOS (universal) and static Linux (x86_64 and arm64), each archive with `THIRD_PARTY_LICENSES.txt`, and an install script that verifies downloads against `SHA256SUMS`.
- Licensed under MIT OR Apache-2.0.

[Unreleased]: https://github.com/Hippynet/stream-tools/compare/0.1.0.1...HEAD
[0.1.0.1]: https://github.com/Hippynet/stream-quality-probe/releases/tag/0.1.0.1
