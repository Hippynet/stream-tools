# Streamprobe for Mac

A native macOS app for spot-checking a stream: paste a URL, press Check, watch it live, stop,
read the verdict and save the report. It's built on `streamprobe` itself and adds no diagnostics
of its own.

## How it works

The app runs the bundled `streamprobe` binary with `--live-json` and shows what it reports.
Every measurement, threshold and finding comes from the Rust code, so the app and the CLI can't
disagree.

With `--live-json`, `streamprobe` writes newline-delimited JSON on stdout and anything meant
for people on stderr. There's no time limit unless `-t` is given: the app stops the run.

| Line | When | What it carries |
|---|---|---|
| `start` | once, at once | the version and the URL |
| `live` | every 250 ms | what the terminal dashboard shows (connection phase, meters, loudness, stereo state, delivery, now playing), the `expect` section when a test signal is expected, the in-progress findings as the dashboard computes them, and the events since the last line |
| `report` | about once a second | the report as `--json` writes it, in progress: timeline, connection, headers, format, frames, ffprobe |
| `final` | once, at the end | the report, the text report and the exit code |
| `error` | when ffmpeg is missing or won't start | a code and a message |

The app stops a run with SIGINT and gives it three seconds before SIGKILL. If the app goes away,
`streamprobe` notices that nothing reads its stdout and stops listening to the station.

## The window

- **Toolbar:** the URL (typed, pasted or dropped; playlist links are followed by `streamprobe`),
  the live status and elapsed time, Check and Stop. Options: duration, "Ignore bad TLS
  certificate" (`--insecure`), "Allow internal addresses" (`--allow-internal`) and "Expect a test
  signal" (`--expect`: a 1 kHz tone or GLITS). The button names any option you've changed.
- **Starting screen:** the streams checked lately, kept on this Mac only. Addresses with a user
  name, a password or a query (where tokens go) are never kept.
- **Sidebar:** the verdict (Healthy, Warnings, Problems) and the findings, worst first. Select a
  finding to see what it means and what to check, from [docs/FINDINGS.md](../docs/FINDINGS.md)
  (bundled at build time, so the app never drifts from the docs), and where it happened on the
  timeline.
- **Live:** the station, its format and what's playing; whether an expected test signal is
  arriving, on which channels and at what level; level meters, loudness, stereo state, delivery,
  quality; and the timeline, drawn natively with the same rows as the terminal dashboard.
- **Details:** station, server, connection timing, TLS, redirects, format, frames, ffprobe and
  every response header.
- **Events:** the event log.
- **Save Report** (⌘S text, ⇧⌘S JSON) writes exactly what `-o` writes. ⌘N opens another window
  for a second check.

Timeline highlights use a small display-only table (`FindingHighlight.swift`): which events or
timeline rows belong to which finding. It never decides whether something is a problem.

## Listening only

The app only ever listens. Sending a test signal takes over what a station's listeners hear, so
that stays in `stream-tools send`, with its targets file and its spelled-out confirmation.

## Station text is data

Titles, headers, ICY fields, certificate issuers and ffprobe output come from the station's
server. The app shows them as plain text only: no Markdown, no links. The report lists these
fields in `untrusted_fields`.

## Build

Needs macOS 14 or later, Xcode, Rust and ffmpeg (`brew install ffmpeg`). The build uses Xcode
through `DEVELOPER_DIR` and doesn't change `xcode-select`.

```bash
make mac           # dist/Streamprobe.app, ad-hoc signed
make mac-install   # copies it to ~/Applications
make mac-test      # the Swift unit tests
```

`STREAMPROBE_BIN` points the app at another `streamprobe` while developing.

The app isn't in CI or the release workflow yet. It's built for the Mac you build it on (not a
universal binary) and isn't notarised, so it's for building and running on your own Mac.

## Layout

- `Sources/StreamprobeKit`: decoding the JSON lines, running the process, a check's state,
  finding explanations and timeline highlights. Unit-tested in `Tests/StreamprobeKitTests`
  against recorded lines and a fake `streamprobe`.
- `Sources/StreamprobeApp`: the SwiftUI views.
- `scripts/`: assembling and signing the app, and drawing its icon.
