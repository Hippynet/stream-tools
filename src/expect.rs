//! `probe --expect SIGNAL`: is the test signal we sent (with `send`) what
//! listeners actually get?
//!
//! - `tone[:FREQ]`: a Goertzel filter at FREQ on each channel, every 0.25 s
//!   block. The tone counts as present when it is above PRESENT_DBFS and
//!   holds most of the block's power (so music or noise doesn't pass).
//! - `glits`: the 1 kHz tone as above, plus each channel's break pattern.
//!   10 ms tone levels from the last 8 s are folded onto the 4 s GLITS
//!   cycle; the left channel must break once per cycle and the right twice,
//!   which tells correct, swapped, mono (summed or copied) and one-sided apart.

use std::collections::VecDeque;

use crate::signal::{Signal, GLITS_CYCLE_SEC, GLITS_HZ};
use crate::state::*;

/// The quietest tone that counts as present.
pub const PRESENT_DBFS: f64 = -50.0;
/// Share of a block's power that must be at the tone frequency.
pub const PURITY: f64 = 0.5;
/// A status must hold this many blocks (2 s) before it is reported as a change.
const STABLE_BLOCKS: u32 = 8;
/// 10 ms frames for the GLITS break pattern: 441 samples, exactly 10 cycles of 1 kHz.
const FRAME: usize = 441;
const CYCLE_FRAMES: usize = (GLITS_CYCLE_SEC * 100.0) as usize;
/// GLITS looks at the last two cycles, and needs a bit more than one.
const WINDOW_FRAMES: usize = 2 * CYCLE_FRAMES;
const MIN_FRAMES: usize = CYCLE_FRAMES + 50;
/// How far the frequency may be off before it's "another tone".
fn freq_tolerance(hz: f64) -> f64 {
    (hz * 0.02).max(5.0)
}

/// What the expected signal looks like right now (or overall).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// The expected signal, on both channels, the right way round.
    Ok,
    /// Not there at all.
    Missing,
    /// A clean tone, but at another frequency (see `other_hz`).
    WrongFrequency,
    /// GLITS with left and right the wrong way round.
    Swapped,
    /// GLITS identical on both channels: summed or copied to mono.
    Mono,
    /// The tone is only on the right channel.
    LeftMissing,
    /// The tone is only on the left channel.
    RightMissing,
    /// GLITS expected; a steady tone with no identification breaks arrived.
    NoIdent,
    /// GLITS expected; the tone breaks don't match the GLITS pattern.
    Unrecognised,
}

pub const STATUSES: [Status; 9] = [
    Status::Ok,
    Status::Missing,
    Status::WrongFrequency,
    Status::Swapped,
    Status::Mono,
    Status::LeftMissing,
    Status::RightMissing,
    Status::NoIdent,
    Status::Unrecognised,
];

impl Status {
    pub fn code(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Missing => "missing",
            Status::WrongFrequency => "wrong_frequency",
            Status::Swapped => "swapped",
            Status::Mono => "mono",
            Status::LeftMissing => "left_missing",
            Status::RightMissing => "right_missing",
            Status::NoIdent => "no_ident",
            Status::Unrecognised => "unrecognised",
        }
    }
    fn idx(self) -> usize {
        STATUSES.iter().position(|s| *s == self).unwrap_or(0)
    }
    /// The finding code a status maps to.
    pub fn finding(self) -> &'static str {
        match self {
            Status::Ok => "expected_signal_found",
            Status::Swapped => "channels_swapped",
            Status::Mono => "expected_signal_mono",
            Status::LeftMissing | Status::RightMissing => "expected_signal_one_channel",
            _ => "expected_signal_missing",
        }
    }
}

/// Only signals with something to recognise can be expected.
pub fn parse_expect(s: &str) -> Result<Signal, String> {
    match Signal::parse(s)? {
        sig @ (Signal::Tone(_) | Signal::Glits) => Ok(sig),
        other => Err(format!("--expect can check tone, tone:FREQ or glits, not {other}")),
    }
}

/// Frequency of the expected tone.
pub fn expected_hz(sig: Signal) -> f64 {
    match sig {
        Signal::Tone(hz) => hz,
        _ => GLITS_HZ,
    }
}

/// Human name, e.g. "1000 Hz tone" or "GLITS".
pub fn describe(sig: Signal) -> String {
    match sig {
        Signal::Tone(hz) => format!("{hz:.0} Hz tone"),
        Signal::Glits => "GLITS".into(),
        other => other.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Measurements
// ---------------------------------------------------------------------------
/// Amplitude (peak, linear) of the `hz` component of `x`, Hann-windowed.
pub fn tone_amplitude(x: &[f32], hz: f64) -> f64 {
    let n = x.len();
    if n < 2 {
        return 0.0;
    }
    let w = 2.0 * std::f64::consts::PI * hz / SR as f64;
    let coeff = 2.0 * w.cos();
    let (mut s1, mut s2, mut wsum) = (0f64, 0f64, 0f64);
    for (i, v) in x.iter().enumerate() {
        let win = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (n - 1) as f64).cos();
        wsum += win;
        let s0 = *v as f64 * win + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
    2.0 * power.sqrt() / wsum
}

/// Amplitude of 1 kHz in one 10 ms frame (exactly 10 cycles: no window needed).
fn frame_amplitude(x: impl Iterator<Item = f32>) -> f32 {
    let w = 2.0 * std::f64::consts::PI * GLITS_HZ / SR as f64;
    let coeff = 2.0 * w.cos();
    let (mut s1, mut s2) = (0f64, 0f64);
    for v in x {
        let s0 = v as f64 + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
    (2.0 * power.sqrt() / FRAME as f64) as f32
}

/// A tone on one channel of a block: its amplitude and its share of the power.
#[derive(Clone, Copy, Debug, Default)]
pub struct ToneMeasure {
    pub amp: f64,
    pub purity: f64,
}

impl ToneMeasure {
    pub fn of(x: &[f32], hz: f64) -> Self {
        let amp = tone_amplitude(x, hz);
        let power = x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64;
        let purity = if power > 1e-12 {
            (amp * amp / 2.0 / power).min(1.5)
        } else {
            0.0
        };
        ToneMeasure { amp, purity }
    }
    pub fn present(&self) -> bool {
        amp_db(self.amp) > PRESENT_DBFS && self.purity > PURITY
    }
}

/// If `x` is a clean tone (at any frequency), its frequency: positive-going
/// zero crossings with hysteresis, timed to a fraction of a sample, then
/// confirmed with the Goertzel filter.
pub fn dominant_tone(x: &[f32]) -> Option<f64> {
    let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
    if amp_db(peak as f64) < PRESENT_DBFS {
        return None;
    }
    let h = peak * 0.1;
    let (mut armed, mut first, mut last, mut count) = (false, 0f64, 0f64, 0u32);
    for i in 1..x.len() {
        let (a, b) = (x[i - 1], x[i]);
        if a < -h {
            armed = true;
        }
        if armed && a < 0.0 && b >= 0.0 {
            let t = (i - 1) as f64 + (a / (a - b)) as f64;
            if count == 0 {
                first = t;
            }
            last = t;
            count += 1;
            armed = false;
        }
    }
    if count < 3 || last <= first {
        return None;
    }
    let hz = (count - 1) as f64 / (last - first) * SR as f64;
    ToneMeasure::of(x, hz).present().then_some(hz)
}

// ---------------------------------------------------------------------------
// GLITS break patterns
// ---------------------------------------------------------------------------
/// What one channel's 10 ms tone levels look like over the GLITS cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// No 1 kHz tone.
    Absent,
    /// One 250 ms break per cycle: the GLITS left channel.
    Left,
    /// Two 250 ms breaks 500 ms apart: the GLITS right channel.
    Right,
    /// No breaks, but three -6 dB dips: left and right summed (mono).
    Sum,
    /// A steady tone, no breaks or dips.
    Steady,
    /// Something else.
    Other,
}

/// Off-runs (start bin, length) of a folded on/off profile, on a circle.
fn circular_runs(off: &[bool]) -> Vec<(usize, usize)> {
    let n = off.len();
    let Some(on_at) = off.iter().position(|o| !o) else {
        return vec![(0, n)];
    };
    let mut runs = Vec::new();
    let mut start = None;
    for k in 1..=n {
        let i = (on_at + k) % n;
        match (off[i], start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                runs.push((s, (i + n - s) % n));
                start = None;
            }
            _ => {}
        }
    }
    runs
}

/// Fold (frame index, amplitude) onto the cycle and find the runs where the
/// level is below `thresh` in most cycles.
fn runs_below(frames: &[(u64, f32)], thresh: f32) -> Vec<(usize, usize)> {
    let mut below = [0u32; CYCLE_FRAMES];
    let mut total = [0u32; CYCLE_FRAMES];
    for (i, a) in frames {
        let b = (*i % CYCLE_FRAMES as u64) as usize;
        total[b] += 1;
        if *a < thresh {
            below[b] += 1;
        }
    }
    let off: Vec<bool> = (0..CYCLE_FRAMES)
        .map(|b| total[b] > 0 && 2 * below[b] > total[b])
        .collect();
    circular_runs(&off)
}

/// The GLITS pattern of one channel's frames (frame index, 1 kHz amplitude).
pub fn channel_pattern(frames: &[(u64, f32)], present: bool) -> Pattern {
    if !present || frames.len() < MIN_FRAMES {
        return Pattern::Absent;
    }
    let mut amps: Vec<f32> = frames.iter().map(|(_, a)| *a).collect();
    amps.sort_by(f32::total_cmp);
    let reference = amps[amps.len() * 9 / 10];
    if amp_db(reference as f64) < PRESENT_DBFS {
        return Pattern::Absent;
    }
    let breaks = runs_below(frames, reference * 0.3);
    let is_break = |len: usize| (10..=45).contains(&len); // 100-450 ms
    if breaks.iter().any(|(_, len)| !is_break(*len)) {
        return Pattern::Other;
    }
    match breaks.len() {
        1 => Pattern::Left,
        2 => {
            let d = (breaks[1].0 + CYCLE_FRAMES - breaks[0].0) % CYCLE_FRAMES;
            if (40..=60).contains(&d.min(CYCLE_FRAMES - d)) {
                Pattern::Right
            } else {
                Pattern::Other
            }
        }
        0 => match runs_below(frames, reference * 0.75).len() {
            0 => Pattern::Steady,
            3 => Pattern::Sum,
            _ => Pattern::Other,
        },
        _ => Pattern::Other,
    }
}

/// Combine the two channels' GLITS patterns.
pub fn glits_status(left: Pattern, right: Pattern) -> Status {
    use Pattern::*;
    match (left, right) {
        (Absent, Absent) => Status::Missing,
        (Absent, _) => Status::LeftMissing,
        (_, Absent) => Status::RightMissing,
        (Left, Right) => Status::Ok,
        (Right, Left) => Status::Swapped,
        (Sum, Sum) | (Left, Left) | (Right, Right) => Status::Mono,
        (Steady, Steady) => Status::NoIdent,
        _ => Status::Unrecognised,
    }
}

// ---------------------------------------------------------------------------
// The detector (runs in the analysis thread, once per 0.25 s block)
// ---------------------------------------------------------------------------
/// One block's verdict.
#[derive(Clone, Copy, Debug)]
pub struct Verdict {
    /// None while GLITS still has too little audio to judge.
    pub status: Option<Status>,
    /// Tone amplitude per channel (linear), when that channel has it.
    pub level: [Option<f64>; 2],
    /// A clean tone at another frequency.
    pub other_hz: Option<f64>,
}

pub struct Detector {
    signal: Signal,
    hz: f64,
    frame_no: u64,
    frames: VecDeque<(u64, [f32; 2])>,
    present: VecDeque<[bool; 2]>,
    chan: [Vec<f32>; 2],
    /// The other tone found in the previous block: a wrong frequency counts
    /// only when it holds from one block to the next (a held note in music
    /// shouldn't).
    last_other: Option<f64>,
}

impl Detector {
    pub fn new(signal: Signal) -> Self {
        Detector {
            signal,
            hz: expected_hz(signal),
            frame_no: 0,
            frames: VecDeque::with_capacity(WINDOW_FRAMES + 32),
            present: VecDeque::with_capacity(40),
            chan: [Vec::new(), Vec::new()],
            last_other: None,
        }
    }

    /// Feed one block of interleaved stereo samples.
    pub fn block(&mut self, inter: &[f32]) -> Verdict {
        for (c, buf) in self.chan.iter_mut().enumerate() {
            buf.clear();
            buf.extend(inter.iter().skip(c).step_by(2));
        }
        let m = [
            ToneMeasure::of(&self.chan[0], self.hz),
            ToneMeasure::of(&self.chan[1], self.hz),
        ];
        let here = [m[0].present(), m[1].present()];
        let found_other = if !here[0] && !here[1] {
            self.chan
                .iter()
                .find_map(|c| dominant_tone(c))
                .filter(|f| (f - self.hz).abs() > freq_tolerance(self.hz))
        } else {
            None
        };
        let steady = |a: f64, b: f64| (a - b).abs() <= a * 0.01;
        let other_hz = found_other.filter(|f| self.last_other.is_some_and(|l| steady(*f, l)));
        self.last_other = found_other;
        if let Signal::Glits = self.signal {
            return self.glits_block(here, other_hz);
        }
        let status = match here {
            [true, true] => Status::Ok,
            [true, false] => Status::RightMissing,
            [false, true] => Status::LeftMissing,
            [false, false] if other_hz.is_some() => Status::WrongFrequency,
            [false, false] => Status::Missing,
        };
        Verdict {
            status: Some(status),
            level: [here[0].then_some(m[0].amp), here[1].then_some(m[1].amp)],
            other_hz,
        }
    }

    fn glits_block(&mut self, here: [bool; 2], other_hz: Option<f64>) -> Verdict {
        let n = self.chan[0].len().min(self.chan[1].len());
        for f in 0..n / FRAME {
            let a = |c: &Vec<f32>| frame_amplitude(c[f * FRAME..(f + 1) * FRAME].iter().copied());
            self.frames
                .push_back((self.frame_no, [a(&self.chan[0]), a(&self.chan[1])]));
            self.frame_no += 1;
        }
        while self.frames.len() > WINDOW_FRAMES {
            self.frames.pop_front();
        }
        self.present.push_back(here);
        while self.present.len() > WINDOW_FRAMES / 25 {
            self.present.pop_front();
        }
        if self.frames.len() < MIN_FRAMES {
            return Verdict {
                status: None,
                level: [None, None],
                other_hz,
            };
        }
        // a channel has the tone if most blocks in the window do (blocks that
        // hold a break don't)
        let share = |c: usize| self.present.iter().filter(|p| p[c]).count() * 2 >= self.present.len();
        let mut level = [None, None];
        let mut pattern = [Pattern::Absent; 2];
        for c in 0..2 {
            let frames: Vec<(u64, f32)> = self.frames.iter().map(|(i, a)| (*i, a[c])).collect();
            pattern[c] = channel_pattern(&frames, share(c));
            if pattern[c] != Pattern::Absent {
                let mut amps: Vec<f32> = frames.iter().map(|(_, a)| *a).collect();
                amps.sort_by(f32::total_cmp);
                level[c] = Some(amps[amps.len() * 9 / 10] as f64);
            }
        }
        let mut status = glits_status(pattern[0], pattern[1]);
        if status == Status::Missing && other_hz.is_some() {
            status = Status::WrongFrequency;
        }
        Verdict {
            status: Some(status),
            level,
            other_hz,
        }
    }
}

// ---------------------------------------------------------------------------
// Bookkeeping in State
// ---------------------------------------------------------------------------
/// What --expect found so far (in `State::expect`).
#[derive(Clone, Debug)]
pub struct ExpectState {
    pub signal: Signal,
    /// Audio seconds with a verdict.
    pub checked_sec: f64,
    /// Seconds per status (indexed like STATUSES).
    pub status_sec: [f64; 9],
    /// Seconds checked, and seconds OK, since the signal was first found.
    pub since_found_sec: f64,
    pub ok_since_found_sec: f64,
    /// Seconds checked from when it was first found to when it was last OK:
    /// its span.
    pub span_sec: f64,
    /// When the expected signal was first confirmed (seconds since start).
    pub found_at: Option<f64>,
    /// When it was last OK.
    pub last_ok_at: Option<f64>,
    /// How often it was lost (for STABLE_BLOCKS or more) and came back,
    /// inside its span.
    pub returns: u32,
    /// Blocks since it was last OK.
    off_blocks: u32,
    /// Seconds per status since it was last OK (indexed like STATUSES).
    after_sec: [f64; 9],
    /// The current status, once it has held for STABLE_BLOCKS.
    pub status: Option<Status>,
    candidate: Option<(Status, u32)>,
    pub level_sum: [f64; 2],
    pub level_n: [u64; 2],
    pub other_hz: Option<f64>,
}

impl ExpectState {
    pub fn new(signal: Signal) -> Self {
        ExpectState {
            signal,
            checked_sec: 0.0,
            status_sec: [0.0; 9],
            since_found_sec: 0.0,
            ok_since_found_sec: 0.0,
            span_sec: 0.0,
            found_at: None,
            last_ok_at: None,
            returns: 0,
            off_blocks: 0,
            after_sec: [0.0; 9],
            status: None,
            candidate: None,
            level_sum: [0.0; 2],
            level_n: [0; 2],
            other_hz: None,
        }
    }

    /// Mean tone level per channel while present (dBFS, sine peak).
    pub fn level_db(&self, c: usize) -> Option<f64> {
        (self.level_n[c] > 0).then(|| amp_db(self.level_sum[c] / self.level_n[c] as f64))
    }

    /// Mean of both channels' levels.
    pub fn level_db_both(&self) -> Option<f64> {
        let n = self.level_n[0] + self.level_n[1];
        (n > 0).then(|| amp_db((self.level_sum[0] + self.level_sum[1]) / n as f64))
    }

    pub fn seconds(&self, s: Status) -> f64 {
        self.status_sec[s.idx()]
    }

    /// The overall verdict: OK once found (`present_pct` says how steadily);
    /// otherwise the fault seen longest, if it lasted at least 3 s and a fifth
    /// of the time checked; otherwise missing.
    pub fn verdict(&self) -> Status {
        if self.found_at.is_some() {
            return Status::Ok;
        }
        STATUSES
            .iter()
            .filter(|s| !matches!(s, Status::Ok | Status::Missing))
            .map(|s| (*s, self.seconds(*s)))
            .filter(|(_, sec)| *sec >= 3.0 && *sec >= 0.2 * self.checked_sec)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(Status::Missing, |(s, _)| s)
    }

    /// Percentage of its span (first found to last OK) that the signal was OK.
    pub fn present_pct(&self) -> Option<f64> {
        (self.span_sec > 0.0).then(|| 100.0 * self.ok_since_found_sec / self.span_sec)
    }

    /// When the signal was last OK, if it has since been gone for long
    /// enough to count as lost (STABLE_BLOCKS). None while it is still
    /// there, or was never found.
    pub fn ended_at(&self) -> Option<f64> {
        self.last_ok_at.filter(|_| self.off_blocks >= STABLE_BLOCKS)
    }

    /// The fault seen longest since the signal was last OK, if it lasted at
    /// least 3 s: the signal didn't just stop, it arrived damaged.
    pub fn fault_after(&self) -> Option<(Status, f64)> {
        [Status::Swapped, Status::Mono, Status::LeftMissing, Status::RightMissing]
            .into_iter()
            .map(|s| (s, self.after_sec[s.idx()]))
            .filter(|(_, sec)| *sec >= 3.0)
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Found, but not as one steady block: lost and back again inside its
    /// span, there less than 80% of that span, or damaged afterwards.
    pub fn intermittent(&self) -> bool {
        self.found_at.is_some()
            && (self.returns > 0 || self.present_pct().is_some_and(|p| p < 80.0) || self.fault_after().is_some())
    }
}

/// Record one block's verdict at time `now`, logging status changes as events.
pub fn record(st: &mut State, v: Verdict, now: f64) {
    let Some(e) = st.expect.as_mut() else { return };
    let Some(status) = v.status else { return };
    e.checked_sec += BLOCK_SEC;
    e.status_sec[status.idx()] += BLOCK_SEC;
    for (c, l) in v.level.iter().enumerate() {
        if let Some(l) = l {
            e.level_sum[c] += l;
            e.level_n[c] += 1;
        }
    }
    if v.other_hz.is_some() {
        e.other_hz = v.other_hz;
    }
    let first_ok = status == Status::Ok && e.found_at.is_none();
    if first_ok {
        e.found_at = Some(now);
    }
    if e.found_at.is_some() {
        e.since_found_sec += BLOCK_SEC;
        if status == Status::Ok {
            e.ok_since_found_sec += BLOCK_SEC;
        }
    }
    if status == Status::Ok {
        // back after being lost: it comes and goes
        if e.last_ok_at.is_some() && e.off_blocks >= STABLE_BLOCKS {
            e.returns += 1;
        }
        e.last_ok_at = Some(now);
        e.span_sec = e.since_found_sec;
        e.off_blocks = 0;
        e.after_sec = [0.0; 9];
    } else if e.found_at.is_some() {
        e.off_blocks += 1;
        e.after_sec[status.idx()] += BLOCK_SEC;
    }
    // a change of status is reported once it has held for STABLE_BLOCKS
    // (the first OK straight away: that's the "from when")
    let n = match e.candidate {
        Some((s, n)) if s == status => n + 1,
        _ => 1,
    };
    e.candidate = Some((status, n));
    if e.status == Some(status) || (n < STABLE_BLOCKS && !first_ok) {
        return;
    }
    let prev = e.status.replace(status);
    let (sig, found) = (e.signal, e.found_at.is_some());
    let level = e.level_db_both();
    let other = e.other_hz;
    let (lvl, code, msg) = match status {
        Status::Ok => (
            Level::Ok,
            "expected_signal_found",
            format!(
                "Expected {} found{}{}",
                describe(sig),
                level.map_or(String::new(), |l| format!(" at {l:.1} dBFS")),
                if sig == Signal::Glits {
                    ", left and right the right way round"
                } else {
                    ""
                }
            ),
        ),
        Status::Swapped => (
            Level::Bad,
            "channels_swapped",
            "GLITS: left and right are swapped".to_string(),
        ),
        Status::Mono => (
            Level::Bad,
            "expected_signal_mono",
            "GLITS: the same on both channels (mono somewhere in the chain)".to_string(),
        ),
        Status::LeftMissing | Status::RightMissing => (
            Level::Bad,
            "expected_signal_one_channel",
            format!(
                "Expected {} only on the {} channel",
                describe(sig),
                if status == Status::LeftMissing { "right" } else { "left" }
            ),
        ),
        _ if prev == Some(Status::Ok) || found => (
            Level::Warn,
            "expected_signal_lost",
            format!("Expected {} lost ({})", describe(sig), why_missing(status, other)),
        ),
        _ => return, // not there yet: the final finding says so
    };
    st.event(now, lvl, code, msg);
}

/// Why the expected signal counts as missing, for messages.
pub fn why_missing(status: Status, other_hz: Option<f64>) -> String {
    match (status, other_hz) {
        (Status::WrongFrequency, Some(hz)) => format!("a tone at {hz:.0} Hz instead"),
        (Status::NoIdent, _) => "a steady tone, but no GLITS identification breaks".into(),
        (Status::Unrecognised, _) => "the tone's breaks don't match the GLITS pattern".into(),
        _ => "not in the audio".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::{ALIGN_DBFS, GLITS_LEFT_BREAKS, GLITS_RAMP_SEC, GLITS_RIGHT_BREAKS};

    const A: f64 = 0.125_893; // -18 dBFS

    /// The GLITS gain at time t for a channel's breaks: the same formula as
    /// the lavfi expression `send` gives ffmpeg.
    fn gain(t: f64, breaks: &[(f64, f64)]) -> f64 {
        let q = (t + 0.5).rem_euclid(GLITS_CYCLE_SEC) - 0.5;
        breaks
            .iter()
            .map(|(s, e)| {
                let g = (0.5 + (s - q).max(q - e) / GLITS_RAMP_SEC).clamp(0.0, 1.0);
                0.5 - 0.5 * (std::f64::consts::PI * g).cos()
            })
            .product()
    }

    /// `secs` of interleaved stereo from `f(t) -> (left, right)`, starting at `t0`.
    fn pcm(secs: f64, t0: f64, f: impl Fn(f64) -> (f64, f64)) -> Vec<f32> {
        let n = (secs * SR as f64) as usize;
        let mut v = Vec::with_capacity(2 * n);
        let mut noise = 0x2545_f491_4f6c_dd1du64;
        for i in 0..n {
            let t = t0 + i as f64 / SR as f64;
            let (l, r) = f(t);
            // a little noise, like a codec's: -70 dBFS
            noise ^= noise << 13;
            noise ^= noise >> 7;
            noise ^= noise << 17;
            let d = ((noise >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * 0.000_6;
            v.push((l + d) as f32);
            v.push((r - d) as f32);
        }
        v
    }

    fn sine(hz: f64, t: f64) -> f64 {
        A * (2.0 * std::f64::consts::PI * hz * t).sin()
    }

    fn glits(t: f64) -> (f64, f64) {
        let s = sine(GLITS_HZ, t);
        (s * gain(t, &GLITS_LEFT_BREAKS), s * gain(t, &GLITS_RIGHT_BREAKS))
    }

    /// Run the detector over `audio` and return the last verdict and the state.
    fn run(sig: Signal, audio: &[f32]) -> (Verdict, ExpectState) {
        let mut d = Detector::new(sig);
        let mut st = State {
            expect: Some(ExpectState::new(sig)),
            ..Default::default()
        };
        let mut last = None;
        for (i, b) in audio.as_chunks::<{ BLOCK_FRAMES * 2 }>().0.iter().enumerate() {
            let v = d.block(b);
            record(&mut st, v, i as f64 * BLOCK_SEC);
            last = Some(v);
        }
        (last.expect("at least one block"), st.expect.unwrap())
    }

    #[test]
    fn finds_a_tone_and_its_level() {
        let audio = pcm(5.0, 0.0, |t| (sine(1000.0, t), sine(1000.0, t)));
        let (v, e) = run(Signal::Tone(1000.0), &audio);
        assert_eq!(v.status, Some(Status::Ok));
        assert_eq!(e.verdict(), Status::Ok);
        assert_eq!(e.found_at, Some(0.0));
        let l = e.level_db_both().unwrap();
        assert!((l - ALIGN_DBFS).abs() < 0.2, "level {l}");
        // and at another expected frequency
        let audio = pcm(3.0, 0.0, |t| (sine(440.0, t), sine(440.0, t)));
        assert_eq!(run(Signal::Tone(440.0), &audio).1.verdict(), Status::Ok);
    }

    #[test]
    fn a_missing_tone_is_missing() {
        let silence = pcm(5.0, 0.0, |_| (0.0, 0.0));
        let (v, e) = run(Signal::Tone(1000.0), &silence);
        assert_eq!(
            (v.status, e.verdict(), e.found_at),
            (Some(Status::Missing), Status::Missing, None)
        );
        // music-like content with some 1 kHz in it: not a tone
        let busy = pcm(5.0, 0.0, |t| {
            let m = 0.3 * (2.0 * std::f64::consts::PI * 220.0 * t).sin()
                + 0.2 * (2.0 * std::f64::consts::PI * 3150.0 * t).sin();
            (m + 0.3 * sine(1000.0, t), m)
        });
        assert_eq!(run(Signal::Tone(1000.0), &busy).1.verdict(), Status::Missing);
    }

    #[test]
    fn a_tone_at_the_wrong_frequency_is_named() {
        // e.g. a 44.1/48 kHz sample-rate mix-up turns 1000 Hz into 1088 Hz
        for hz in [440.0, 1088.4] {
            let audio = pcm(5.0, 0.0, |t| (sine(hz, t), sine(hz, t)));
            let (v, e) = run(Signal::Tone(1000.0), &audio);
            assert_eq!(v.status, Some(Status::WrongFrequency));
            assert_eq!(e.verdict(), Status::WrongFrequency);
            let other = e.other_hz.unwrap();
            assert!((other - hz).abs() < 1.0, "{hz} measured as {other}");
        }
        // a small error is tolerated: still "missing" isn't claimed as another tone
        assert!(dominant_tone(
            &pcm(0.25, 0.0, |t| (sine(1000.0, t), 0.0))
                .iter()
                .step_by(2)
                .copied()
                .collect::<Vec<_>>()
        )
        .is_some_and(|f| (f - 1000.0).abs() < 0.5));
    }

    #[test]
    fn a_tone_on_one_channel_only() {
        let audio = pcm(5.0, 0.0, |t| (sine(1000.0, t), 0.0));
        let (v, e) = run(Signal::Tone(1000.0), &audio);
        assert_eq!(
            (v.status, e.verdict()),
            (Some(Status::RightMissing), Status::RightMissing)
        );
        assert_eq!(e.verdict().finding(), "expected_signal_one_channel");
    }

    #[test]
    fn glits_the_right_way_round_is_ok_from_any_starting_point() {
        for t0 in [0.0, 1.37, 2.9, 3.99] {
            let (v, e) = run(Signal::Glits, &pcm(12.0, t0, glits));
            assert_eq!(v.status, Some(Status::Ok), "start {t0}");
            assert_eq!(e.verdict(), Status::Ok);
            assert!(e.found_at.is_some_and(|t| t < 6.0), "found at {:?}", e.found_at);
            let l = e.level_db_both().unwrap();
            assert!((l - ALIGN_DBFS).abs() < 0.5, "level {l}");
        }
    }

    #[test]
    fn glits_swapped_is_swapped() {
        let (v, e) = run(
            Signal::Glits,
            &pcm(12.0, 0.7, |t| {
                let (l, r) = glits(t);
                (r, l)
            }),
        );
        assert_eq!(v.status, Some(Status::Swapped));
        assert_eq!((e.verdict(), e.found_at), (Status::Swapped, None));
        assert_eq!(e.verdict().finding(), "channels_swapped");
    }

    #[test]
    fn glits_summed_or_copied_to_mono_is_mono() {
        let sum = |t: f64| {
            let (l, r) = glits(t);
            ((l + r) / 2.0, (l + r) / 2.0)
        };
        let left_copy = |t: f64| {
            let (l, _) = glits(t);
            (l, l)
        };
        for f in [&sum as &dyn Fn(f64) -> (f64, f64), &left_copy] {
            let (v, e) = run(Signal::Glits, &pcm(12.0, 2.2, f));
            assert_eq!(v.status, Some(Status::Mono));
            assert_eq!(e.verdict(), Status::Mono);
        }
    }

    #[test]
    fn glits_with_a_channel_missing_or_no_breaks() {
        let (_, e) = run(Signal::Glits, &pcm(12.0, 0.0, |t| (glits(t).0, 0.0)));
        assert_eq!(e.verdict(), Status::RightMissing);
        let (_, e) = run(Signal::Glits, &pcm(12.0, 0.0, |t| (0.0, glits(t).1)));
        assert_eq!(e.verdict(), Status::LeftMissing);
        // a plain tone when GLITS was expected
        let (_, e) = run(Signal::Glits, &pcm(12.0, 0.0, |t| (sine(1000.0, t), sine(1000.0, t))));
        assert_eq!(e.verdict(), Status::NoIdent);
        let (_, e) = run(Signal::Glits, &pcm(12.0, 0.0, |_| (0.0, 0.0)));
        assert_eq!(e.verdict(), Status::Missing);
    }

    #[test]
    fn glits_arriving_late_is_found_when_it_arrives() {
        // 6 s of silence (the sender not started yet), then GLITS
        let audio = pcm(20.0, 0.0, |t| if t < 6.0 { (0.0, 0.0) } else { glits(t) });
        let (_, e) = run(Signal::Glits, &audio);
        assert_eq!(e.verdict(), Status::Ok);
        let at = e.found_at.unwrap();
        assert!((6.0..13.0).contains(&at), "found at {at}");
        assert!(e.present_pct().unwrap() > 90.0);
    }

    #[test]
    fn a_burst_of_glits_is_found_from_start_to_end_not_intermittent() {
        // the probe listens for 60 s; GLITS is sent from 10 s to 40 s, with
        // silence or noise (programme audio) either side
        for noisy in [false, true] {
            let around = |t: f64| {
                if noisy {
                    let n = ((t * 7919.0).sin() * 43758.5453).fract() * 0.2;
                    (n, -n * 0.7)
                } else {
                    (0.0, 0.0)
                }
            };
            let audio = pcm(
                60.0,
                0.0,
                |t| if (10.0..40.0).contains(&t) { glits(t) } else { around(t) },
            );
            let (_, e) = run(Signal::Glits, &audio);
            let (at, end) = (e.found_at.unwrap(), e.ended_at().expect("it ended"));
            assert!((10.0..17.0).contains(&at), "noisy {noisy}: found at {at}");
            assert!((38.0..49.0).contains(&end), "noisy {noisy}: ended at {end}");
            assert_eq!(e.returns, 0, "noisy {noisy}");
            assert!(e.present_pct().unwrap() > 90.0, "noisy {noisy}: {:?}", e.present_pct());
            assert!(!e.intermittent(), "noisy {noisy}");
        }
    }

    #[test]
    fn only_tone_and_glits_can_be_expected() {
        assert_eq!(parse_expect("glits"), Ok(Signal::Glits));
        assert_eq!(parse_expect("tone:440"), Ok(Signal::Tone(440.0)));
        assert!(parse_expect("pink").is_err() && parse_expect("sweep").is_err());
    }
}
