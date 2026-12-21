//! Test signals: what `send` generates (with ffmpeg's lavfi sources) and what
//! `probe --expect` listens for.

use std::fmt;

/// EBU R68 alignment level: a sine whose peak is 18 dB below full scale.
pub const ALIGN_DBFS: f64 = -18.0;
/// GLITS: a 1 kHz tone, in 4 s cycles. The left channel breaks for 250 ms at
/// the start of each cycle; 250 ms after it returns, the right channel breaks
/// for 250 ms, has tone for 250 ms and breaks for 250 ms again.
pub const GLITS_HZ: f64 = 1000.0;
pub const GLITS_CYCLE_SEC: f64 = 4.0;
/// Breaks as (start, end) seconds into the cycle.
pub const GLITS_LEFT_BREAKS: [(f64, f64); 1] = [(0.0, 0.25)];
pub const GLITS_RIGHT_BREAKS: [(f64, f64); 2] = [(0.5, 0.75), (1.0, 1.25)];
/// Raised-cosine ramp across each break edge, so nothing clicks.
pub const GLITS_RAMP_SEC: f64 = 0.002;
/// The log sweep: 20 Hz to 20 kHz in 20 s, repeating.
pub const SWEEP_SEC: f64 = 20.0;
/// anoisesrc pink noise is -14.18 dBFS RMS at amplitude 1 (measured over
/// 60 s); this amplitude gives -18 dBFS RMS.
const PINK_AMPLITUDE: f64 = 0.644;
/// Sample rate of every generated signal (and of the probe's analysis).
pub const SIGNAL_RATE: u32 = 44100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    /// A sine on both channels at the alignment level.
    Tone(f64),
    Glits,
    Sweep,
    Pink,
    Silence,
}

impl Signal {
    /// `tone`, `tone:FREQ`, `glits`, `sweep`, `pink` or `silence`.
    pub fn parse(s: &str) -> Result<Signal, String> {
        let s = s.trim().to_ascii_lowercase();
        let (name, arg) = match s.split_once(':') {
            Some((n, a)) => (n, Some(a)),
            None => (s.as_str(), None),
        };
        let sig = match name {
            "tone" => {
                let hz = match arg {
                    None => 1000.0,
                    Some(a) => a
                        .trim_end_matches("hz")
                        .parse::<f64>()
                        .map_err(|_| format!("'{a}' is not a frequency in Hz (e.g. tone:440)"))?,
                };
                if !(20.0..=20000.0).contains(&hz) {
                    return Err(format!("tone frequency must be 20 to 20000 Hz, not {hz}"));
                }
                Signal::Tone(hz)
            }
            "glits" => Signal::Glits,
            "sweep" => Signal::Sweep,
            "pink" => Signal::Pink,
            "silence" => Signal::Silence,
            _ => {
                return Err(format!(
                    "unknown signal '{name}' (choose tone, tone:FREQ, glits, sweep, pink or silence)"
                ))
            }
        };
        if arg.is_some() && !matches!(sig, Signal::Tone(_)) {
            return Err(format!("'{name}' takes no parameter"));
        }
        Ok(sig)
    }

    /// The ffmpeg lavfi graph that generates this signal: stereo, SIGNAL_RATE,
    /// endless (the caller limits it with -t). Built only from our own
    /// constants and a validated frequency.
    pub fn lavfi(&self) -> String {
        let a = 10f64.powf(ALIGN_DBFS / 20.0);
        let r = SIGNAL_RATE;
        match *self {
            Signal::Tone(hz) => {
                let x = format!("{a:.6}*sin(2*PI*{hz}*t)");
                format!("aevalsrc='{x}|{x}':s={r}:c=stereo")
            }
            Signal::Glits => {
                let tone = format!("{a:.6}*sin(2*PI*{GLITS_HZ}*t)");
                let gains = |breaks: &[(f64, f64)]| breaks.iter().map(|&(s, e)| glits_break(s, e)).collect::<Vec<_>>();
                let left = [tone.clone()]
                    .into_iter()
                    .chain(gains(&GLITS_LEFT_BREAKS))
                    .collect::<Vec<_>>();
                let right = [tone].into_iter().chain(gains(&GLITS_RIGHT_BREAKS)).collect::<Vec<_>>();
                format!("aevalsrc='{}|{}':s={r}:c=stereo", left.join("*"), right.join("*"))
            }
            Signal::Sweep => {
                // exponential chirp: f(t) = f0 * k^(t/T), phase 2*pi*f0*T/ln(k) * (k^(t/T) - 1),
                // with 5 ms fades where it wraps from 20 kHz back to 20 Hz
                let tau = format!("mod(t,{SWEEP_SEC})");
                let x = format!(
                    "{a:.6}*clip(min({tau},{SWEEP_SEC}-{tau})/0.005,0,1)*sin(2*PI*20*{SWEEP_SEC}/log(1000)*(exp(log(1000)*{tau}/{SWEEP_SEC})-1))"
                );
                format!("aevalsrc='{x}|{x}':s={r}:c=stereo")
            }
            Signal::Pink => {
                // independent noise on each channel (seeds 1 and 2): stereo, not mono
                let n = |seed: u32| format!("anoisesrc=c=pink:a={PINK_AMPLITUDE}:r={r}:s={seed}");
                format!("{}[l];{}[r];[l][r]join=inputs=2:channel_layout=stereo", n(1), n(2))
            }
            Signal::Silence => format!("anullsrc=r={r}:cl=stereo"),
        }
    }
}

/// aevalsrc gain through one GLITS break [start, end) of the 4 s cycle: 0
/// inside, 1 outside, with a raised-cosine ramp of GLITS_RAMP_SEC centred on
/// each edge. The cycle position is shifted by half a second so that the
/// left break at 0 s doesn't straddle the wrap.
fn glits_break(start: f64, end: f64) -> String {
    let q = format!("(mod(t+0.5,{GLITS_CYCLE_SEC})-0.5)");
    format!("(0.5-0.5*cos(PI*clip(0.5+max({start}-{q},{q}-{end})/{GLITS_RAMP_SEC},0,1)))")
}

impl fmt::Display for Signal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Signal::Tone(hz) => write!(f, "tone:{hz}"),
            Signal::Glits => f.write_str("glits"),
            Signal::Sweep => f.write_str("sweep"),
            Signal::Pink => f.write_str("pink"),
            Signal::Silence => f.write_str("silence"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_signal_names() {
        assert_eq!(Signal::parse("tone"), Ok(Signal::Tone(1000.0)));
        assert_eq!(Signal::parse("TONE:440"), Ok(Signal::Tone(440.0)));
        assert_eq!(Signal::parse("tone:997.5Hz"), Ok(Signal::Tone(997.5)));
        assert_eq!(Signal::parse("glits"), Ok(Signal::Glits));
        assert_eq!(Signal::parse("silence"), Ok(Signal::Silence));
        for bad in [
            "",
            "tone:",
            "tone:abc",
            "tone:10",
            "tone:30000",
            "tone:nan",
            "glits:2",
            "noise",
        ] {
            assert!(Signal::parse(bad).is_err(), "{bad} should be refused");
        }
        assert_eq!(Signal::Tone(440.0).to_string(), "tone:440");
    }

    #[test]
    fn lavfi_graphs_hold_only_our_own_text() {
        for s in [
            Signal::Tone(1000.0),
            Signal::Tone(440.0),
            Signal::Glits,
            Signal::Sweep,
            Signal::Pink,
            Signal::Silence,
        ] {
            let g = s.lavfi();
            assert!(
                g.chars().all(|c| c.is_ascii_graphic()),
                "{s}: unexpected characters in {g}"
            );
            assert!(!g.contains("movie") && !g.contains("file"), "{s}: {g}");
        }
        assert!(Signal::Glits.lavfi().contains("1000"));
    }
}
