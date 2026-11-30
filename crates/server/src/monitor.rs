//! Loudness and errors of every station being decoded, for monitoring
//! (`/api/v1/monitor`, `/api/v1/metrics`): with Settings > Receiver >
//! Monitoring on, every station of the main receiver and of every multiplex
//! mapped to a stream is decoded, so a script (an SNMP bridge, Prometheus)
//! can watch for silence, a station too quiet or too loud, errors.
//!
//! Loudness as ITU-R BS.1770 (K-weighting, 48 kHz stereo, ungated): the
//! momentary (400 ms) and short-term (3 s) loudness, the mean and the highest
//! momentary of the last minute, in LUFS; the sample peak of the last minute
//! in dBFS; how long the station has been silent (momentary under
//! `SILENCE_LUFS`). Errors of the last minute from the decoder's counters.

use magicdab_dab::audio::AudioStats;
use magicdab_dab::receiver::{ServiceKey, SignalInfo};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

const RATE: usize = 48_000;
/// 100 ms blocks: 4 make the momentary loudness, 30 the short-term, 600 a minute.
const BLOCK: usize = RATE / 10;
const MINUTE_BLOCKS: usize = 600;
/// Under this (momentary) a station counts as silent.
pub const SILENCE_LUFS: f32 = -55.0;
/// A station whose audio stopped coming is forgotten after this.
const STALE: Duration = Duration::from_secs(30);

/// A biquad, direct form I.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    fn new(b: [f64; 3], a: [f64; 2]) -> Self {
        Biquad { b, a, ..Default::default() }
    }

    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1] - self.a[0] * self.y[0] - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// The K-weighting of BS.1770 at 48 kHz: the head's shelf, then the RLB high-pass.
fn k_weighting() -> [Biquad; 2] {
    [
        Biquad::new([1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85], [-1.690_659_293_182_41, 0.732_480_774_215_85]),
        Biquad::new([1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21]),
    ]
}

fn lufs(mean_square: f64) -> Option<f32> {
    (mean_square > 1e-12).then(|| (-0.691 + 10.0 * mean_square.log10()) as f32)
}

fn dbfs(peak: f32) -> Option<f32> {
    (peak > 1e-6).then(|| 20.0 * peak.log10())
}

/// The loudness meter of one station.
pub struct Meter {
    filters: [[Biquad; 2]; 2],
    energy: f64,
    peak: f32,
    samples: usize,
    /// (mean square, sample peak) of the last minute's 100 ms blocks.
    blocks: VecDeque<(f64, f32)>,
    silent_since: Option<Instant>,
    last: Instant,
}

impl Default for Meter {
    fn default() -> Self {
        Meter {
            filters: [k_weighting(), k_weighting()],
            energy: 0.0,
            peak: 0.0,
            samples: 0,
            blocks: VecDeque::with_capacity(MINUTE_BLOCKS),
            silent_since: None,
            last: Instant::now(),
        }
    }
}

impl Meter {
    /// 48 kHz interleaved stereo.
    pub fn feed(&mut self, pcm: &[f32], now: Instant) {
        self.last = now;
        for frame in pcm.chunks_exact(2) {
            for (ch, &s) in frame.iter().enumerate() {
                let [f1, f2] = &mut self.filters[ch];
                let y = f2.run(f1.run(s as f64));
                self.energy += y * y;
                self.peak = self.peak.max(s.abs());
            }
            self.samples += 1;
            if self.samples == BLOCK {
                if self.blocks.len() == MINUTE_BLOCKS {
                    self.blocks.pop_front();
                }
                self.blocks.push_back((self.energy / BLOCK as f64, self.peak));
                (self.energy, self.peak, self.samples) = (0.0, 0.0, 0);
                let silent = self.momentary().is_none_or(|l| l < SILENCE_LUFS);
                match (silent, self.silent_since) {
                    (true, None) => self.silent_since = Some(now),
                    (false, Some(_)) => self.silent_since = None,
                    _ => {}
                }
            }
        }
    }

    /// Loudness of the last `n` blocks (sum of the channels' mean squares).
    fn over(&self, n: usize) -> Option<f32> {
        if self.blocks.len() < n.min(4) {
            return None;
        }
        let k = n.min(self.blocks.len());
        lufs(self.blocks.iter().rev().take(k).map(|b| b.0).sum::<f64>() / k as f64)
    }

    pub fn momentary(&self) -> Option<f32> {
        self.over(4)
    }

    /// The short-term loudness (3 s) of every second of the last minute, the
    /// last one now (for a chart that opens with the minute before it).
    pub fn history(&self) -> Vec<Option<f64>> {
        let e: Vec<f64> = self.blocks.iter().map(|b| b.0).collect();
        let mut ends = Vec::new();
        let mut j = e.len();
        while j >= 10 && ends.len() < 60 {
            ends.push(j);
            j -= 10;
        }
        ends.reverse();
        ends.into_iter()
            .map(|j| {
                let k = j.min(30);
                lufs(e[j - k..j].iter().sum::<f64>() / k as f64).map(|v| (f64::from(v) * 10.0).round() / 10.0)
            })
            .collect()
    }

    pub fn json(&self, now: Instant) -> Value {
        let n = self.blocks.len();
        // (the highest momentary loudness: windows of 4 blocks)
        let mut max: Option<f32> = None;
        if n >= 4 {
            let e: Vec<f64> = self.blocks.iter().map(|b| b.0).collect();
            let mut sum: f64 = e[..4].iter().sum();
            let mut best = sum;
            for (new, old) in e[4..].iter().zip(&e) {
                sum += new - old;
                best = best.max(sum);
            }
            max = lufs(best / 4.0);
        }
        let peak = self.blocks.iter().map(|b| b.1).fold(0.0f32, f32::max);
        // (in f64: an f32 written to JSON shows its binary tail, -14.300000190734863)
        let r1 = |v: Option<f32>| v.map(|x| (f64::from(x) * 10.0).round() / 10.0);
        json!({
            "momentary": r1(self.momentary()),
            "shortTerm": r1(self.over(30)),
            "mean60": r1(self.over(MINUTE_BLOCKS)),
            "max60": r1(max),
            "peak60": r1(dbfs(peak)),
            "silentSeconds": self.silent_since.map(|t| now.duration_since(t).as_secs()).unwrap_or(0),
            "seconds": n as f32 / 10.0,
        })
    }
}

/// The decoder's counters a minute ago and now: the errors of the last minute.
#[derive(Default)]
struct Errors {
    history: VecDeque<(Instant, AudioStats)>,
}

impl Errors {
    fn note(&mut self, s: &AudioStats, now: Instant) {
        self.history.push_back((now, s.clone()));
        while self.history.front().is_some_and(|(t, _)| now.duration_since(*t) > Duration::from_secs(60)) && self.history.len() > 1 {
            self.history.pop_front();
        }
    }

    fn json(&self) -> Value {
        let (Some((t0, a)), Some((t1, b))) = (self.history.front(), self.history.back()) else { return Value::Null };
        // (a restarted decoder counts from 0 again)
        let d = |x: u64, y: u64| y.saturating_sub(x);
        let au = d(a.au_ok, b.au_ok) + d(a.au_errors, b.au_errors);
        let au_err = d(a.au_errors, b.au_errors);
        let frames = d(a.frames, b.frames);
        json!({
            "seconds": t1.duration_since(*t0).as_secs(),
            "auErrorPercent": (au > 0).then(|| (au_err as f64 * 1000.0 / au as f64).round() / 10.0),
            "auErrors": au_err,
            "aus": au,
            "frameErrors": d(a.frame_errors, b.frame_errors),
            "frames": frames,
            "rsCorrectedBytes": d(a.rs_corrected_bytes, b.rs_corrected_bytes),
            "rsUncorrectable": d(a.rs_uncorrectable, b.rs_uncorrectable),
            "totals": b,
        })
    }
}

#[derive(Default)]
struct Station {
    meter: Option<Meter>,
    errors: Errors,
    seen: Option<Instant>,
}

/// Every station measured, by the channel of its multiplex.
#[derive(Default)]
pub struct Monitor {
    stations: HashMap<(String, ServiceKey), Station>,
    signals: HashMap<String, SignalLog>,
}

/// One second of a multiplex's reception.
#[derive(Clone, Copy)]
struct SignalSecond {
    /// Unix time.
    t: u64,
    synced: bool,
    /// dB, only from a tuner or a recording (an ETI/EDI stream has none).
    snr: Option<f32>,
    /// FIB error ratio.
    fic: f32,
}

/// The reception of a multiplex, a value a second for the last minute.
#[derive(Default)]
struct SignalLog {
    seconds: VecDeque<SignalSecond>,
    /// The second being summed: its time, samples, SNR sum, FIC sum, synced throughout.
    acc: Option<(u64, u32, f64, f64, bool)>,
    /// From a tuner or a recording: the SNR means something.
    rf: bool,
    seen: Option<Instant>,
}

impl SignalLog {
    fn note(&mut self, s: &SignalInfo, t: u64, now: Instant) {
        self.seen = Some(now);
        if self.acc.is_some_and(|a| a.0 != t) {
            self.close();
        }
        let a = self.acc.get_or_insert((t, 0, 0.0, 0.0, true));
        a.1 += 1;
        a.2 += f64::from(s.snr);
        a.3 += f64::from(s.fib_error_rate);
        a.4 &= s.synced;
        self.rf = s.input == "rf";
    }

    fn close(&mut self) {
        let Some((t, n, snr, fic, synced)) = self.acc.take() else { return };
        let n = f64::from(n.max(1));
        if self.seconds.len() == 60 {
            self.seconds.pop_front();
        }
        self.seconds.push_back(SignalSecond { t, synced, snr: (self.rf && synced).then_some((snr / n) as f32), fic: (fic / n) as f32 });
    }

    fn json(&self, history: bool, now: u64) -> Value {
        let r1 = |v: f64| (v * 10.0).round() / 10.0;
        let snrs: Vec<f64> = self.seconds.iter().filter_map(|s| s.snr).map(f64::from).collect();
        let n = self.seconds.len();
        let mut v = json!({
            "seconds": n,
            "snrMin60": snrs.iter().copied().reduce(f64::min).map(r1),
            "snrMean60": (!snrs.is_empty()).then(|| r1(snrs.iter().sum::<f64>() / snrs.len() as f64)),
            "ficErrorPercent60": (n > 0).then(|| r1(self.seconds.iter().map(|s| f64::from(s.fic)).sum::<f64>() * 100.0 / n as f64)),
            "unsyncedSeconds60": self.seconds.iter().filter(|s| !s.synced).count(),
        });
        if history {
            // [seconds ago, SNR, FIC errors %]
            v["history"] = json!(self
                .seconds
                .iter()
                .map(|s| json!([now.saturating_sub(s.t), s.snr.map(|x| r1(f64::from(x))), r1(f64::from(s.fic) * 100.0)]))
                .collect::<Vec<_>>());
        }
        v
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Monitor {
    /// The signal of a multiplex (main or side receiver) as it comes.
    pub fn signal(&mut self, channel: &str, s: &SignalInfo) {
        let log = self.signals.entry(channel.to_string()).or_default();
        log.note(s, unix_now(), Instant::now());
    }

    /// The reception of a multiplex over the last minute: SNR (lowest, mean),
    /// FIC errors, seconds without sync; with `history` every second of it.
    pub fn signal_json(&self, channel: &str, history: bool) -> Value {
        match self.signals.get(channel) {
            Some(l) => l.json(history, unix_now()),
            None => Value::Null,
        }
    }

    pub fn audio(&mut self, channel: &str, key: ServiceKey, pcm: &[f32]) {
        let now = Instant::now();
        let st = self.stations.entry((channel.to_string(), key)).or_default();
        st.meter.get_or_insert_with(Meter::default).feed(pcm, now);
        st.seen = Some(now);
    }

    pub fn stats(&mut self, channel: &str, key: ServiceKey, stats: &AudioStats) {
        let now = Instant::now();
        let st = self.stations.entry((channel.to_string(), key)).or_default();
        st.errors.note(stats, now);
        st.seen = Some(now);
    }

    /// Stations no longer decoded (another channel, monitoring off) go.
    pub fn sweep(&mut self) {
        self.stations.retain(|_, s| s.seen.is_some_and(|t| t.elapsed() < STALE));
        self.signals.retain(|_, s| s.seen.is_some_and(|t| t.elapsed() < STALE));
    }

    /// What is known of a station: its loudness (when its sound is decoded)
    /// and the errors of the last minute.
    pub fn station_json(&self, channel: &str, key: ServiceKey, history: bool) -> (Value, Value) {
        let now = Instant::now();
        match self.stations.get(&(channel.to_string(), key)) {
            Some(s) => {
                let audio = s.meter.as_ref().filter(|m| now.duration_since(m.last) < Duration::from_secs(5)).map(|m| {
                    let mut v = m.json(now);
                    if history {
                        v["history"] = json!(m.history());
                    }
                    v
                });
                (audio.unwrap_or(Value::Null), s.errors.json())
            }
            None => (Value::Null, Value::Null),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(freq: f32, amp: f32, seconds: f32) -> Vec<f32> {
        let n = (RATE as f32 * seconds) as usize;
        (0..n)
            .flat_map(|i| {
                let v = amp * (2.0 * std::f32::consts::PI * freq * i as f32 / RATE as f32).sin();
                [v, v]
            })
            .collect()
    }

    #[test]
    fn a_full_scale_1khz_tone_in_both_channels_is_about_0_lufs() {
        // (BS.1770: a 0 dBFS 1 kHz sine in one channel is -3.01 LUFS; in two, about 0)
        let mut m = Meter::default();
        m.feed(&tone(1000.0, 1.0, 5.0), Instant::now());
        let l = m.momentary().unwrap();
        assert!((l - 0.0).abs() < 0.3, "{l}");
        let v = m.json(Instant::now());
        assert!((v["peak60"].as_f64().unwrap()).abs() < 0.1);
    }

    #[test]
    fn twenty_db_less_is_twenty_lu_less() {
        let mut m = Meter::default();
        m.feed(&tone(1000.0, 0.1, 5.0), Instant::now());
        assert!((m.momentary().unwrap() + 20.0).abs() < 0.3);
    }

    #[test]
    fn silence_is_counted() {
        let mut m = Meter::default();
        let t0 = Instant::now();
        m.feed(&tone(1000.0, 0.5, 1.0), t0);
        assert_eq!(m.json(t0)["silentSeconds"], json!(0));
        m.feed(&vec![0.0; RATE * 2 * 3], t0);
        assert!(m.silent_since.is_some());
        assert!(m.momentary().is_none());
    }

    #[test]
    fn the_loudest_moment_of_the_minute_is_kept() {
        let mut m = Meter::default();
        let now = Instant::now();
        m.feed(&tone(1000.0, 0.01, 3.0), now);
        m.feed(&tone(1000.0, 1.0, 0.5), now);
        m.feed(&tone(1000.0, 0.01, 3.0), now);
        let v = m.json(now);
        assert!(v["max60"].as_f64().unwrap() > -1.0);
        assert!(v["momentary"].as_f64().unwrap() < -35.0);
    }

    #[test]
    fn a_minute_of_history_one_value_a_second() {
        let mut m = Meter::default();
        m.feed(&tone(1000.0, 0.1, 70.0), Instant::now());
        let h = m.history();
        assert_eq!(h.len(), 60);
        assert!(h.iter().all(|v| v.is_some_and(|l| (l + 20.0).abs() < 0.5)));
        let mut short = Meter::default();
        short.feed(&tone(1000.0, 0.1, 2.55), Instant::now());
        assert_eq!(short.history().len(), 2);
    }

    #[test]
    fn a_minute_of_reception() {
        let mut log = SignalLog::default();
        let now = Instant::now();
        let sig =
            |snr: f32, fic: f32, synced: bool| SignalInfo { input: "rf".into(), synced, snr, fib_error_rate: fic, ..Default::default() };
        for t in 0..70u64 {
            // (two samples a second; second 65 without sync)
            log.note(&sig(10.0 + (t % 3) as f32, 0.02, t != 65), 1000 + t, now);
            log.note(&sig(12.0 + (t % 3) as f32, 0.0, t != 65), 1000 + t, now);
        }
        log.close();
        let v = log.json(true, 1069);
        assert_eq!(v["seconds"], json!(60));
        assert_eq!(v["snrMin60"], json!(11.0));
        assert_eq!(v["unsyncedSeconds60"], json!(1));
        assert_eq!(v["ficErrorPercent60"], json!(1.0));
        let h = v["history"].as_array().unwrap();
        assert_eq!(h.len(), 60);
        assert_eq!(h[59], json!([0, 11.0, 1.0]));
        // (a stream: no SNR)
        let mut edi = SignalLog::default();
        edi.note(&SignalInfo { input: "eti".into(), synced: true, ..Default::default() }, 5, now);
        edi.close();
        assert_eq!(edi.json(false, 5)["snrMin60"], Value::Null);
    }

    #[test]
    fn errors_of_the_last_minute() {
        let mut e = Errors::default();
        let t = Instant::now();
        e.note(&AudioStats { au_ok: 100, au_errors: 0, ..Default::default() }, t);
        e.note(&AudioStats { au_ok: 190, au_errors: 10, ..Default::default() }, t + Duration::from_secs(10));
        let v = e.json();
        assert_eq!(v["auErrors"], json!(10));
        assert_eq!(v["auErrorPercent"], json!(10.0));
    }
}
