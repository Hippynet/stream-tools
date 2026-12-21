//! Turns measurements into findings: (level, stable code, message).
//! The codes are a stable interface (documented in docs/FINDINGS.md) that
//! scripts consuming `--json` rely on: don't rename them casually.

use crate::expect::{describe, why_missing, ExpectState, Status};
use crate::signal::Signal;
use crate::state::*;

pub struct Finding {
    pub level: Level,
    pub code: String,
    pub msg: String,
}

pub fn codec_name(st: &State) -> Option<String> {
    // our decoder sniffs the bytes (ignores Content-Type); ffprobe may trust the header
    if let Some(c) = &st.in_codec {
        return c.split_whitespace().next().map(String::from);
    }
    st.ffprobe_audio.as_ref()?.get("codec_name")?.as_str().map(String::from)
}

/// Codec profile (e.g. "LC", "HE-AAC"). ffprobe's value is only used when it
/// identified the same codec as our decoder (it may trust a wrong Content-Type).
pub fn codec_profile(st: &State) -> Option<String> {
    let codec = codec_name(st);
    let a = st.ffprobe_audio.as_ref();
    let same = a.and_then(|a| a.get("codec_name")).and_then(|v| v.as_str()) == codec.as_deref();
    let probe = a
        .and_then(|a| a.get("profile"))
        .and_then(|v| v.as_str())
        .filter(|p| same && *p != "unknown")
        .map(String::from);
    probe.or_else(|| {
        st.in_codec
            .as_ref()
            .and_then(|c| regex!(r"\(([^)]*AAC[^)]*|LC|Main|LTP)\)").captures(c))
            .map(|c| c[1].to_string())
    })
}

pub fn declared_kbps(st: &State) -> Option<u32> {
    if let Some(v) = st.header("icy-br") {
        if let Ok(n) = v.split(',').next().unwrap_or("").trim().parse() {
            return Some(n);
        }
    }
    if let Some(c) = st
        .header("ice-audio-info")
        .and_then(|i| regex!(r"bitrate=(\d+)").captures(i))
    {
        if let Ok(n) = c[1].parse() {
            return Some(n);
        }
    }
    let br = st
        .ffprobe_audio
        .as_ref()
        .and_then(|a| a.get("bit_rate"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u64>().ok());
    br.map(|b| (b / 1000) as u32).or(st.in_bitrate)
}

/// Percent of audible (non-silent) time in each channel state.
pub fn channel_pct(st: &State) -> ([f64; 7], f64) {
    let audible: f64 = CLASSES
        .iter()
        .filter(|c| **c != Class::Silence)
        .map(|c| st.class_sec[c.idx()])
        .sum();
    let mut p = [0.0; 7];
    if audible > 0.0 {
        for c in CLASSES.iter().filter(|c| **c != Class::Silence) {
            p[c.idx()] = 100.0 * st.class_sec[c.idx()] / audible;
        }
    }
    (p, audible)
}

const CTYPES: &[(&str, &[&str])] = &[
    ("mp3", &["audio/mpeg", "audio/mp3", "audio/mpeg3"]),
    (
        "aac",
        &["audio/aac", "audio/aacp", "audio/x-aac", "audio/mp4", "audio/x-m4a"],
    ),
    ("vorbis", &["application/ogg", "audio/ogg", "audio/vorbis"]),
    ("opus", &["application/ogg", "audio/ogg", "audio/opus", "audio/webm"]),
    ("flac", &["audio/flac", "audio/x-flac", "application/ogg", "audio/ogg"]),
];

/// All findings, worst first.
pub fn findings(st: &State, now: f64, final_: bool) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();
    let mut add = |level: Level, code: &str, msg: String| {
        out.push(Finding {
            level,
            code: code.to_string(),
            msg,
        })
    };

    if let Some((code, msg)) = &st.fatal {
        add(Level::Bad, code, msg.clone());
        if let (Some(t), false) = (&st.tls_error, code == "tls_cert") {
            add(
                Level::Bad,
                "tls_cert",
                format!("TLS certificate problem: {t} - browsers and apps will refuse this stream"),
            );
        }
        return out;
    }
    let elapsed = now;
    let c = st.first_conn.as_ref().or(st.conn.as_ref());

    // connection ------------------------------------------------------------
    if let Some(c) = c {
        let slow = c.connect_ms > 500.0 || c.headers_ms > 2000.0;
        add(
            if slow { Level::Warn } else { Level::Ok },
            if slow { "connect_slow" } else { "connect" },
            format!(
                "Connected: tcp {:.0} ms, headers {:.0} ms{}",
                c.connect_ms,
                c.headers_ms,
                if slow { " (slow)" } else { "" }
            ),
        );
    }
    if let Some(t) = &st.tls_error {
        add(
            Level::Bad,
            "tls_cert",
            format!("TLS certificate problem: {t} - browsers and apps will refuse this stream"),
        );
    } else if let Some(d) = c.and_then(|c| c.cert_days_left).filter(|d| *d < 14.0) {
        add(
            Level::Warn,
            "tls_expiring",
            format!("TLS certificate expires in {d:.0} days"),
        );
    }
    if st.final_url.starts_with("http://") {
        add(
            Level::Info,
            "plain_http",
            "Plain HTTP - web players on HTTPS sites will block it (mixed content)".into(),
        );
    }
    if st.redirects.len() > 2 {
        add(
            Level::Warn,
            "many_redirects",
            format!("{} redirects before the stream", st.redirects.len()),
        );
    }

    // headers / format --------------------------------------------------------
    let ctype = st
        .header("content-type")
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let codec = codec_name(st);
    if let (Some(codec), false, false) = (&codec, ctype.is_empty(), st.mode_direct) {
        if let Some((_, exp)) = CTYPES.iter().find(|(c, _)| c == codec) {
            if !exp.contains(&ctype.as_str()) {
                add(
                    Level::Warn,
                    "content_type_mismatch",
                    format!(
                        "Content-Type '{ctype}' doesn't match codec {codec} (expected {}) - some players/smart speakers will refuse it",
                        exp[0]
                    ),
                );
            }
        }
    }
    if !st.mode_direct && !st.headers.is_empty() && st.metaint == 0 {
        add(
            Level::Info,
            "no_icy_metadata",
            "Server sent no ICY metadata (no now-playing titles)".into(),
        );
    } else if st.metaint > 0 && (final_ || elapsed > 45.0) && st.titles.is_empty() {
        add(
            Level::Warn,
            "no_title",
            "ICY metadata enabled but no StreamTitle received".into(),
        );
    }
    if let Some(t) = &st.title {
        if ["", "-", "unknown", "n/a"].contains(&t.trim().to_lowercase().as_str()) {
            add(
                Level::Warn,
                "empty_title",
                format!("Now-playing title is empty/placeholder: '{t}'"),
            );
        }
    }
    if st.meta_non_utf8 {
        add(
            Level::Warn,
            "metadata_not_utf8",
            "Metadata isn't UTF-8 - accented characters may show garbled in apps".into(),
        );
    }
    if st.in_channels == Some(1) {
        add(Level::Info, "mono_stream", "Stream is encoded MONO (1 channel)".into());
    }
    if let Some(r) = st.in_rate.filter(|r| *r < 32000) {
        add(Level::Warn, "low_sample_rate", format!("Low sample rate {r} Hz"));
    }
    let decl = declared_kbps(st);
    if let (Some(d), Some(m)) = (decl, st.measured_kbps()) {
        let vbr = matches!(codec.as_deref(), Some("vorbis" | "opus" | "flac"));
        if st.audio_sec > 20.0 && !vbr && d > 0 && (m - d as f64).abs() / d as f64 > 0.25 {
            add(
                Level::Warn,
                "bitrate_mismatch",
                format!("Measured bitrate {m:.0} kb/s vs declared {d} kb/s (icy-br / encoder mismatch)"),
            );
        }
    }

    // delivery -----------------------------------------------------------------
    // nothing decoded yet: a problem at the end of any run of 5 s+, or live after 10 s
    let nothing_yet = st.fatal.is_none() && st.first_audio.is_none() && (elapsed > 10.0 || (final_ && elapsed >= 5.0));
    if st.no_audio || nothing_yet {
        add(
            Level::Bad,
            "no_audio",
            "Connected but no audio could be decoded - wrong format, corrupt stream or source sending nothing".into(),
        );
    }
    if st.audio_sec > 0.0 {
        if st.underruns > 0 {
            add(
                Level::Bad,
                "underrun",
                format!(
                    "{} listener buffer underrun(s) - listeners hear drop-outs / buffering",
                    st.underruns
                ),
            );
        } else if elapsed > 15.0 {
            add(
                Level::Ok,
                "delivery",
                "Delivered in realtime, no listener buffer underruns".into(),
            );
        }
        if let Some(rt) = st.realtime_ratio().filter(|r| *r < 0.97 && elapsed > 20.0) {
            add(
                Level::Warn,
                "slow_delivery",
                format!("Data arriving slower than realtime ({rt:.2}x)"),
            );
        }
    }
    if st.stalls > 0 {
        add(
            Level::Bad,
            "stall",
            format!("{} stall(s) where the server stopped sending data", st.stalls),
        );
    }
    if st.disconnects > 0 {
        add(
            Level::Bad,
            "disconnect",
            format!("{} disconnect(s) during the test", st.disconnects),
        );
    }
    let fr = &st.frames.stats;
    if fr.sync_losses > 0 {
        let level = if fr.sync_losses >= 20 || fr.junk_bytes >= 65536 {
            Level::Bad
        } else if fr.sync_losses >= 3 || fr.junk_bytes >= 4096 {
            Level::Warn
        } else {
            Level::Info // a one-off is usually harmless
        };
        let cause = if st.metaint > 0 {
            "corruption, a relay or proxy injecting data, or a wrong icy-metaint leaving metadata in the audio"
        } else {
            "corruption, or a relay or proxy injecting data"
        };
        add(
            level,
            "frame_sync",
            format!(
                "Lost frame sync {} time(s): {} byte(s) of non-audio data inside the stream - {cause}",
                fr.sync_losses, fr.junk_bytes
            ),
        );
    }
    if fr.format_changes > 0 {
        add(
            Level::Warn,
            "format_change",
            format!(
                "Stream format changed {} time(s) mid-stream ({}) - the encoder restarted with different settings; some players stop or play at the wrong speed",
                fr.format_changes,
                fr.summary().unwrap_or_default()
            ),
        );
    }
    if st.decode_errors > 0 {
        add(
            if st.decode_errors > 20 { Level::Bad } else { Level::Warn },
            "decode_errors",
            format!(
                "{} decoder error(s) - corrupt frames from the encoder, a broken relay, or reconnect splices",
                st.decode_errors
            ),
        );
    }

    // expected test signal (--expect) -------------------------------------------------
    if let Some(e) = &st.expect {
        if let Some((level, code, msg)) = expect_finding(e, st.audio_sec, final_) {
            add(level, code, msg);
        }
    }

    // audio -------------------------------------------------------------------------
    let total: f64 = st.class_sec.iter().sum();
    if total >= 5.0 {
        let (pct, audible) = channel_pct(st);
        let sil = 100.0 * st.class_sec[Class::Silence.idx()] / total;
        if st.silence_events > 0 {
            let longest = st.silence_longest.max(st.silence_run);
            add(
                Level::Bad,
                "dead_air",
                format!("Dead air: {} silence run(s), longest {longest:.0}s", st.silence_events),
            );
        } else if sil > 50.0 {
            add(
                Level::Bad,
                "mostly_silent",
                format!("Mostly silent ({sil:.0}% of the time)"),
            );
        } else if total > 10.0 {
            add(Level::Ok, "no_dead_air", "No dead air".into());
        }
        if audible >= 5.0 && st.in_channels != Some(1) {
            let p = |c: Class| pct[c.idx()];
            let one = p(Class::LeftOnly) + p(Class::RightOnly);
            if one > 20.0 {
                let side = if p(Class::LeftOnly) > p(Class::RightOnly) {
                    "left"
                } else {
                    "right"
                };
                add(
                    Level::Bad,
                    "dead_channel",
                    format!("Only the {side} channel carries audio ({one:.0}% of the time) - check encoder input cabling / channel mapping"),
                );
            }
            if p(Class::OutOfPhase) > 10.0 {
                add(
                    Level::Bad,
                    "out_of_phase",
                    format!(
                        "Out of phase {:.0}% of the time - one channel is inverted; mono listeners (phones, smart speakers) hear it thin or vanish",
                        p(Class::OutOfPhase)
                    ),
                );
            }
            // a test tone is mono by design: with --expect, the expected signal is the check
            let content = st.expect.is_none();
            if content && p(Class::MonoContent) > 80.0 {
                add(
                    Level::Warn,
                    "mono_content",
                    format!(
                        "Mono content in a stereo stream ({:.0}% of the time) - encoder input is mono, or the programme is speech from a mono mic",
                        p(Class::MonoContent)
                    ),
                );
            } else if content && p(Class::MonoContent) > 30.0 {
                add(
                    Level::Info,
                    "partly_mono",
                    format!(
                        "Mono content {:.0}% of the time (normal for speech, odd for music)",
                        p(Class::MonoContent)
                    ),
                );
            } else if content && p(Class::Stereo) > 50.0 {
                add(
                    Level::Ok,
                    "stereo",
                    format!("True stereo ({:.0}% of the time)", p(Class::Stereo)),
                );
            }
        }
        if st.dc_n > 0 {
            let (l, r) = (st.dc[0] / st.dc_n as f64, st.dc[1] / st.dc_n as f64);
            if l.abs().max(r.abs()) > 0.01 {
                add(
                    Level::Warn,
                    "dc_offset",
                    format!("DC offset (L {l:+.3}, R {r:+.3}) - faulty sound card / mixer output"),
                );
            }
        }
    }

    if let (Some(i), true) = (st.lufs_i, st.audio_sec > 15.0) {
        if i < -26.0 {
            add(
                Level::Warn,
                "too_quiet",
                format!("Very quiet: {i:.1} LUFS integrated (stations are typically -16 to -9)"),
            );
        } else if i > -7.0 {
            add(
                Level::Warn,
                "too_loud",
                format!("Extremely loud: {i:.1} LUFS - likely clipping / over-processing"),
            );
        } else {
            add(Level::Ok, "loudness", format!("Loudness {i:.1} LUFS integrated"));
        }
    }
    let samples = (st.audio_sec * SR as f64 * 2.0).max(1.0);
    let over_pct = 100.0 * st.overs_total as f64 / samples;
    if over_pct > 0.1 {
        add(
            Level::Bad,
            "clipping",
            format!(
                "Heavy clipping: {} samples over 0 dBFS ({over_pct:.2}% of samples), true peak {:+.1} dBTP - turn the source/processing down",
                st.overs_total, st.tpk_max
            ),
        );
    } else if st.overs_total > 50 || st.tpk_max > 1.0 {
        add(
            Level::Warn,
            "clipping",
            format!(
                "Peaks exceed 0 dBFS after decoding (true peak {:+.1} dBTP, {} samples over) - encoder input too hot; set the limiter ceiling to about -1 dBTP",
                st.tpk_max, st.overs_total
            ),
        );
    } else if st.clip_total > 200 {
        add(
            Level::Warn,
            "full_scale",
            format!("{} samples at full scale - audio is hitting 0 dBFS", st.clip_total),
        );
    }

    // ...and narrow: its bandwidth says nothing about the stream's quality
    if let (Some(bw), true) = (st.bandwidth, st.spec_n >= 10 && st.expect.is_none()) {
        let bw = bw / 1000.0;
        if bw < 11.0 {
            let why = match decl {
                Some(d) if d >= 96 => {
                    format!("; at {d} kb/s this means the source was a very low-quality stream re-encoded up")
                }
                _ => " (very low bitrate or poor source)".into(),
            };
            add(
                Level::Bad,
                "low_bandwidth",
                format!("Audio bandwidth only ~{bw:.1} kHz - dull / phone-like{why}"),
            );
        } else if let (Some(d), true) = (decl, bw < 15.5) {
            if d >= 160 {
                add(
                    Level::Warn,
                    "upscaled_source",
                    format!("Bandwidth ~{bw:.1} kHz is low for {d} kb/s - source was probably a lower-quality stream re-encoded up"),
                );
            } else if bw < 15.0 {
                add(
                    Level::Info,
                    "reduced_bandwidth",
                    format!("Audio bandwidth ~{bw:.1} kHz (typical of low bitrate)"),
                );
            } else {
                add(Level::Ok, "bandwidth", format!("Audio bandwidth ~{bw:.1} kHz"));
            }
        } else if bw < 15.0 {
            add(
                Level::Info,
                "reduced_bandwidth",
                format!("Audio bandwidth ~{bw:.1} kHz (typical of low bitrate)"),
            );
        } else {
            add(Level::Ok, "bandwidth", format!("Audio bandwidth ~{bw:.1} kHz"));
        }
    }

    out.sort_by_key(|f| std::cmp::Reverse(f.level)); // stable: keeps order within a level
    out
}

/// The finding for `--expect`: found (with when and how loud), or what is
/// wrong. Live (not `final_`), a fault is shown only after 10 s of audio.
fn expect_finding(e: &ExpectState, audio_sec: f64, final_: bool) -> Option<(Level, &'static str, String)> {
    let name = describe(e.signal);
    let v = e.verdict();
    if v == Status::Ok {
        let at = e.found_at.unwrap_or(0.0);
        let pct = e.present_pct().unwrap_or(100.0);
        // "from A to B" when it was one block that has since stopped
        let when = match e.ended_at() {
            Some(end) => format!("from {at:.1} s to {end:.1} s after the start"),
            None => format!("{at:.1} s after the start"),
        };
        if e.intermittent() {
            let last = e.last_ok_at.unwrap_or(at);
            let msg = match e.fault_after() {
                Some((fault, sec)) => format!(
                    "Expected {name} found {when}, then for {sec:.0} s it arrived {}",
                    match fault {
                        Status::Swapped => "with left and right swapped",
                        Status::Mono => "mono (the same on both channels)",
                        Status::LeftMissing => "on the right channel only",
                        _ => "on the left channel only",
                    }
                ),
                None if e.returns > 0 => format!(
                    "Expected {name} came and went: found {at:.1} s after the start, lost and back {} time{} \
                     up to {last:.1} s, present {pct:.0}% of that time",
                    e.returns,
                    if e.returns == 1 { "" } else { "s" }
                ),
                None => format!(
                    "Expected {name} found {at:.1} s after the start, but present only {pct:.0}% of the time \
                     up to {last:.1} s"
                ),
            };
            return Some((Level::Warn, "expected_signal_intermittent", msg));
        }
        let levels = match (e.level_db(0), e.level_db(1)) {
            (Some(l), Some(r)) => format!(", level L {l:.1} / R {r:.1} dBFS"),
            _ => String::new(),
        };
        let lr = if e.signal == Signal::Glits {
            ", left and right the right way round"
        } else {
            ""
        };
        return Some((
            Level::Ok,
            "expected_signal_found",
            format!("Expected {name} found {when}{lr}{levels}"),
        ));
    }
    if !final_ && e.checked_sec < 10.0 {
        return None;
    }
    let msg = match v {
        Status::Swapped => "GLITS arrives with left and right swapped - check cabling and the channel mapping of the encoder, processing and any relay".to_string(),
        Status::Mono => "GLITS arrives mono (the same on both channels) - something in the chain sums the channels or copies one to both".to_string(),
        Status::LeftMissing | Status::RightMissing => format!(
            "Expected {name} arrives only on the {} channel",
            if v == Status::LeftMissing { "right" } else { "left" }
        ),
        _ if e.checked_sec == 0.0 && audio_sec > 0.0 => {
            format!("Expected {name} not found: too little audio to check (GLITS needs about 5 s)")
        }
        _ => format!(
            "Expected {name} not found in {:.0} s of audio: {}",
            e.checked_sec,
            why_missing(v, e.other_hz)
        ),
    };
    Some((Level::Bad, v.finding(), msg))
}

pub fn overall(fs: &[Finding]) -> &'static str {
    match fs.iter().map(|f| f.level).max() {
        Some(Level::Bad) => "problems",
        Some(Level::Warn) => "warnings",
        _ => "healthy",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base() -> State {
        State {
            tpk_max: -200.0,
            peak_max: -200.0,
            final_url: "https://example.com/live".into(),
            ..Default::default()
        }
    }

    fn codes(fs: &[Finding]) -> Vec<&str> {
        fs.iter().map(|f| f.code.as_str()).collect()
    }

    #[test]
    fn fatal_error_still_reports_a_bad_certificate() {
        let mut st = base();
        st.fatal = Some(("not_audio".into(), "web page".into()));
        st.tls_error = Some("certificate has expired".into());
        assert_eq!(codes(&findings(&st, 1.0, true)), ["not_audio", "tls_cert"]);
    }

    #[test]
    fn content_type_is_checked_against_the_decoders_codec() {
        let mut st = base();
        st.in_codec = Some("mp3 (mp3float)".into());
        st.headers = vec![("content-type".into(), "audio/aac".into())];
        st.ffprobe_audio = Some(json!({"codec_name": "aac", "profile": "SSR"})); // fooled by the header
        assert!(codes(&findings(&st, 10.0, false)).contains(&"content_type_mismatch"));
        assert_eq!(codec_profile(&st), None);
    }

    #[test]
    fn mono_content_and_dead_air_are_problems_worst_first() {
        let mut st = base();
        st.class_sec[Class::MonoContent.idx()] = 90.0;
        st.class_sec[Class::Stereo.idx()] = 5.0;
        st.class_sec[Class::Silence.idx()] = 5.0;
        st.silence_events = 1;
        st.silence_longest = 5.0;
        let fs = findings(&st, 100.0, true);
        let c = codes(&fs);
        assert!(c.contains(&"mono_content") && c.contains(&"dead_air"), "{c:?}");
        assert_eq!(fs[0].level, Level::Bad);
        assert_eq!(overall(&fs), "problems");
    }

    #[test]
    fn connected_but_nothing_decoded_is_a_problem() {
        let mut st = base();
        st.headers = vec![("content-type".into(), "audio/mpeg".into())];
        assert!(!codes(&findings(&st, 3.0, true)).contains(&"no_audio")); // too short to judge
        let fs = findings(&st, 8.0, true);
        assert!(codes(&fs).contains(&"no_audio"));
        assert_eq!(overall(&fs), "problems");
    }

    fn feed(st: &mut State, status: Status, blocks: usize) {
        let t0 = st.expect.as_ref().map_or(0.0, |e| e.checked_sec);
        for i in 0..blocks {
            let v = crate::expect::Verdict {
                status: Some(status),
                level: [Some(0.12), Some(0.12)],
                other_hz: None,
            };
            crate::expect::record(st, v, t0 + i as f64 * BLOCK_SEC);
        }
    }

    fn with_expect(sig: Signal) -> State {
        let mut st = base();
        st.audio_sec = 30.0;
        st.first_audio = Some(0.5);
        st.class_sec[Class::MonoContent.idx()] = 30.0; // a test tone is L = R
        st.expect = Some(ExpectState::new(sig));
        st
    }

    #[test]
    fn expected_signal_findings() {
        // found: ok, and the mono-content check (which a tone trips) is left out
        let mut st = with_expect(Signal::Glits);
        feed(&mut st, Status::Ok, 120);
        let fs = findings(&st, 30.0, true);
        let c = codes(&fs);
        assert!(
            c.contains(&"expected_signal_found") && !c.contains(&"mono_content"),
            "{c:?}"
        );
        assert_eq!(overall(&fs), "healthy");
        let mut plain = with_expect(Signal::Glits);
        plain.expect = None;
        assert!(codes(&findings(&plain, 30.0, true)).contains(&"mono_content"));

        // swapped, mono, one channel: problems with their own codes
        for (status, code) in [
            (Status::Swapped, "channels_swapped"),
            (Status::Mono, "expected_signal_mono"),
            (Status::RightMissing, "expected_signal_one_channel"),
            (Status::NoIdent, "expected_signal_missing"),
        ] {
            let mut st = with_expect(Signal::Glits);
            feed(&mut st, Status::Missing, 20); // before the sender started
            feed(&mut st, status, 80);
            let fs = findings(&st, 30.0, true);
            assert!(codes(&fs).contains(&code), "{status:?}: {:?}", codes(&fs));
            assert_eq!(overall(&fs), "problems");
        }

        // one block in the middle of the listening window (a send that started
        // after the probe and stopped before it): found from A to B, not intermittent
        let mut st = with_expect(Signal::Glits);
        feed(&mut st, Status::Missing, 100); // 25 s before
        feed(&mut st, Status::Ok, 180); // 45 s of GLITS
        feed(&mut st, Status::Missing, 120); // 30 s after
        let fs = findings(&st, 100.0, true);
        let found = fs.iter().find(|f| f.code == "expected_signal_found").expect("found");
        assert!(
            found.msg.contains("from 25.0 s to 69.8 s after the start"),
            "{}",
            found.msg
        );
        assert_eq!(overall(&fs), "healthy", "{:?}", codes(&fs));
        let e = st.expect.as_ref().unwrap();
        assert_eq!(
            (e.found_at, e.ended_at(), e.present_pct()),
            (Some(25.0), Some(69.75), Some(100.0))
        );
        // still there at the end: no end time
        let mut st = with_expect(Signal::Glits);
        feed(&mut st, Status::Missing, 100);
        feed(&mut st, Status::Ok, 180);
        feed(&mut st, Status::Missing, 4); // a blip shorter than a loss
        let e = st.expect.as_ref().unwrap();
        assert_eq!(e.ended_at(), None);
        assert!(!e.intermittent());
        // brief blips inside a steady signal don't make it intermittent
        let mut st = with_expect(Signal::Tone(1000.0));
        for _ in 0..10 {
            feed(&mut st, Status::Ok, 36);
            feed(&mut st, Status::Missing, 4);
        }
        assert!(codes(&findings(&st, 100.0, true)).contains(&"expected_signal_found"));

        // found, lost, back again: it comes and goes inside its span
        let mut st = with_expect(Signal::Tone(1000.0));
        feed(&mut st, Status::Ok, 80);
        feed(&mut st, Status::Missing, 40);
        feed(&mut st, Status::Ok, 80);
        feed(&mut st, Status::Missing, 40);
        let fs = findings(&st, 60.0, true);
        let f = fs
            .iter()
            .find(|f| f.code == "expected_signal_intermittent")
            .expect("intermittent");
        assert!(f.msg.contains("lost and back 1 time "), "{}", f.msg);
        assert_eq!(overall(&fs), "warnings");
        assert!(st.events.iter().any(|e| e.code == "expected_signal_lost"));
        // present for under 80% of its span, in blips too short to count as lost
        let mut st = with_expect(Signal::Tone(1000.0));
        for _ in 0..20 {
            feed(&mut st, Status::Ok, 4);
            feed(&mut st, Status::Missing, 4);
        }
        feed(&mut st, Status::Ok, 4);
        assert!(codes(&findings(&st, 60.0, true)).contains(&"expected_signal_intermittent"));
        // found, then damaged rather than gone: still flagged
        let mut st = with_expect(Signal::Glits);
        feed(&mut st, Status::Ok, 80);
        feed(&mut st, Status::Swapped, 80);
        let fs = findings(&st, 40.0, true);
        let f = fs
            .iter()
            .find(|f| f.code == "expected_signal_intermittent")
            .expect("intermittent");
        assert!(f.msg.contains("left and right swapped"), "{}", f.msg);

        // never there: missing at the end; live, only after 10 s of checking
        let mut st = with_expect(Signal::Tone(1000.0));
        feed(&mut st, Status::Missing, 20);
        assert!(!codes(&findings(&st, 5.0, false))
            .iter()
            .any(|c| c.starts_with("expected")));
        assert!(codes(&findings(&st, 5.0, true)).contains(&"expected_signal_missing"));
    }

    #[test]
    fn clean_stereo_stream_is_healthy() {
        let mut st = base();
        st.audio_sec = 60.0;
        st.first_audio = Some(0.5);
        st.class_sec[Class::Stereo.idx()] = 60.0;
        st.lufs_i = Some(-14.0);
        let fs = findings(&st, 60.0, true);
        assert_eq!(overall(&fs), "healthy", "{:?}", codes(&fs));
    }
}
