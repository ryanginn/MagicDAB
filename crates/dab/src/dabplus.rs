//! DAB+ superframe synchronisation, Reed-Solomon correction and access unit
//! extraction (ETSI TS 102 563).

use crate::crc::{check_crc16, check_firecode};
use crate::rs::ReedSolomon;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AacFormat {
    /// DAC rate: false = 32 kHz, true = 48 kHz.
    pub dac_48k: bool,
    pub sbr: bool,
    pub stereo: bool,
    pub ps: bool,
    pub mpeg_surround: u8,
}

impl AacFormat {
    pub fn sample_rate(&self) -> u32 {
        if self.dac_48k {
            48_000
        } else {
            32_000
        }
    }

    pub fn num_aus(&self) -> usize {
        match (self.dac_48k, self.sbr) {
            (false, true) => 2,
            (false, false) => 4,
            (true, true) => 3,
            (true, false) => 6,
        }
    }

    pub fn codec_name(&self) -> &'static str {
        match (self.sbr, self.ps) {
            (true, true) => "HE-AAC v2",
            (true, false) => "HE-AAC",
            _ => "AAC-LC",
        }
    }

    /// AudioSpecificConfig with 960 sample frames (implicit SBR/PS signalling).
    pub fn audio_specific_config(&self) -> [u8; 2] {
        let core_sr_index: u8 = match (self.dac_48k, self.sbr) {
            (true, true) => 6,   // 24 kHz
            (true, false) => 3,  // 48 kHz
            (false, true) => 8,  // 16 kHz
            (false, false) => 5, // 32 kHz
        };
        let channels: u8 = if self.stereo { 2 } else { 1 };
        [(2 << 3) | (core_sr_index >> 1), ((core_sr_index & 1) << 7) | (channels << 3) | 0b100]
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DabPlusStats {
    pub superframes: u64,
    pub sync_losses: u64,
    pub rs_corrected_bytes: u64,
    pub rs_corrected_bits: u64,
    pub rs_uncorrectable: u64,
    pub rs_codewords: u64,
    pub au_ok: u64,
    pub au_errors: u64,
    /// Codewords Reed-Solomon corrected only with its least sure bytes erased,
    /// and access units read from them (in au_ok).
    pub rs_erasure_codewords: u64,
    pub au_from_erasures: u64,
    /// Codewords corrected with competing decodings of the Viterbi decoder.
    pub rs_list_codewords: u64,
}

/// A competing decoding of a few bytes of a logical frame (list Viterbi):
/// the bytes it changes (index in the frame, XOR) and how far the decoder's
/// metric put it behind the decoded bytes.
#[derive(Clone, Debug)]
pub struct ByteFix {
    pub margin: u16,
    pub bytes: Vec<(u32, u8)>,
}

/// Competing decodings tried on a failed codeword: the closest ones that touch
/// it, each alone, pairs of the closest few and the three closest together.
const LIST_CANDIDATES: usize = 10;
const LIST_PAIRS_OF: usize = 5;
/// Every access unit has bytes in every codeword of its superframe: with more
/// codewords failed than this, none comes out right however many are corrected,
/// and trying only costs time (a hopeless multiplex: 3.4 times the CPU).
const SOFT_MAX_FAILED: usize = 4;

/// Bytes of a failed codeword erased, least sure first, in turn: each try leaves
/// fewer errors correctable besides (2 e + f <= 10), and the more erased, the
/// likelier a codeword with more errors than that comes out "corrected" all
/// the same (wrongly: about 0.2 % of such words at 2 erasures, 1.5 % at 4,
/// 10 % at 6, 40 % at 8, all at 10). So 2 and 4 first, the competing decodings
/// of the Viterbi decoder next, 6 and 8 last; never 10.
const ERASE_TRIES: [usize; 2] = [2, 4];
const ERASE_LAST: [usize; 2] = [6, 8];

pub struct AccessUnit<'a> {
    pub data: &'a [u8],
    pub crc_ok: bool,
}

pub struct SuperframeDecoder {
    frame_len: usize,
    window: Vec<u8>,
    frames: usize,
    synced: bool,
    fails: u32,
    rs: ReedSolomon,
    sf: Vec<u8>,
    /// How sure the Viterbi decoder was of each byte (window and superframe;
    /// u16::MAX: not known), and the superframe corrected with erasures.
    window_margins: Vec<u16>,
    margins: Vec<u16>,
    erased: Vec<u8>,
    /// The competing decodings of each logical frame in the window.
    window_fixes: std::collections::VecDeque<Vec<ByteFix>>,
    pub format: Option<AacFormat>,
    pub stats: DabPlusStats,
}

impl SuperframeDecoder {
    pub fn new(bitrate: u16) -> Self {
        let frame_len = bitrate as usize * 3;
        SuperframeDecoder {
            frame_len,
            window: Vec::with_capacity(frame_len * 5),
            frames: 0,
            synced: false,
            fails: 0,
            rs: ReedSolomon::new(),
            sf: vec![0; frame_len * 5],
            window_margins: Vec::with_capacity(frame_len * 5),
            margins: vec![u16::MAX; frame_len * 5],
            erased: Vec::new(),
            window_fixes: std::collections::VecDeque::new(),
            format: None,
            stats: DabPlusStats::default(),
        }
    }

    /// Codewords that failed rs_correct, corrected again in a copy of the
    /// superframe (`erased`): with their 2 or 4 least sure bytes erased, else
    /// with competing decodings of the Viterbi decoder put in (and a few
    /// erasures besides), else with 6 or 8 erased (ERASE_TRIES). False if none
    /// was (nothing known about the bytes, or none corrected). Access units are
    /// taken from the copy only where their CRC holds there and failed in the
    /// superframe.
    fn erasure_correct(&mut self, failed: &[usize], count_stats: bool) -> bool {
        let have_margins = self.margins.iter().any(|&m| m != u16::MAX);
        let have_fixes = self.window_fixes.iter().any(|f| !f.is_empty());
        if failed.is_empty() || failed.len() > SOFT_MAX_FAILED || !(have_margins || have_fixes) {
            return false;
        }
        let s = self.frame_len / 24;
        self.erased.clear();
        self.erased.extend_from_slice(&self.sf);
        // the competing decodings by codeword: (margin, [(position, XOR)])
        type Cand = (u16, Vec<(usize, u8)>);
        let mut by_cw: Vec<Vec<Cand>> = vec![Vec::new(); if have_fixes { s } else { 0 }];
        if have_fixes {
            for (slot, fixes) in self.window_fixes.iter().enumerate() {
                for fix in fixes {
                    let mut parts: Vec<(usize, Vec<(usize, u8)>)> = Vec::new();
                    for &(b, x) in &fix.bytes {
                        let p = slot * self.frame_len + b as usize;
                        if p >= 120 * s {
                            continue;
                        }
                        let (j, k) = (p % s, p / s);
                        match parts.iter_mut().find(|q| q.0 == j) {
                            Some(q) => q.1.push((k, x)),
                            None => parts.push((j, vec![(k, x)])),
                        }
                    }
                    for (j, bytes) in parts {
                        by_cw[j].push((fix.margin, bytes));
                    }
                }
            }
        }
        let mut any = false;
        let mut order: Vec<usize> = Vec::with_capacity(120);
        for &j in failed {
            let mut cw0 = [0u8; 120];
            for (k, c) in cw0.iter_mut().enumerate() {
                *c = self.erased[j + s * k];
            }
            order.clear();
            order.extend(0..120);
            order.sort_by_key(|&k| self.margins[j + s * k]);
            let mut done: Option<([u8; 120], bool)> = None;
            if have_margins {
                for f in ERASE_TRIES {
                    let mut cw = cw0;
                    if self.rs.decode_erasures(&mut cw, &order[..f]).is_some() {
                        done = Some((cw, false));
                        break;
                    }
                }
            }
            if done.is_none() && have_fixes {
                let mut cands = std::mem::take(&mut by_cw[j]);
                cands.sort_by_key(|c| c.0);
                cands.truncate(LIST_CANDIDATES);
                let mut subsets: Vec<Vec<usize>> = (0..cands.len()).map(|a| vec![a]).collect();
                let few = cands.len().min(LIST_PAIRS_OF);
                for a in 0..few {
                    for b in a + 1..few {
                        subsets.push(vec![a, b]);
                    }
                }
                if cands.len() >= 3 {
                    subsets.push(vec![0, 1, 2]);
                }
                'subsets: for subset in subsets {
                    let mut cw = cw0;
                    let mut touched = [false; 120];
                    for &c in &subset {
                        for &(k, x) in &cands[c].1 {
                            cw[k] ^= x;
                            touched[k] = true;
                        }
                    }
                    let mut tried = cw;
                    if self.rs.decode(&mut tried).is_some() {
                        done = Some((tried, true));
                        break;
                    }
                    if have_margins {
                        for f in ERASE_TRIES {
                            let erase: Vec<usize> = order.iter().copied().filter(|&k| !touched[k]).take(f).collect();
                            let mut tried = cw;
                            if self.rs.decode_erasures(&mut tried, &erase).is_some() {
                                done = Some((tried, true));
                                break 'subsets;
                            }
                        }
                    }
                }
            }
            if done.is_none() && have_margins {
                for f in ERASE_LAST {
                    let mut cw = cw0;
                    if self.rs.decode_erasures(&mut cw, &order[..f]).is_some() {
                        done = Some((cw, false));
                        break;
                    }
                }
            }
            if let Some((cw, list)) = done {
                for (k, &c) in cw.iter().enumerate() {
                    self.erased[j + s * k] = c;
                }
                if count_stats {
                    if list {
                        self.stats.rs_list_codewords += 1;
                    } else {
                        self.stats.rs_erasure_codewords += 1;
                    }
                }
                any = true;
            }
        }
        any
    }

    fn rs_correct(&mut self, count_stats: bool) -> Vec<usize> {
        let s = self.frame_len / 24; // bitrate / 8
        let mut cw = [0u8; 120];
        let mut failed = Vec::new();
        for j in 0..s {
            for k in 0..120 {
                cw[k] = self.sf[j + s * k];
            }
            match self.rs.decode(&mut cw) {
                Some(n) => {
                    if n > 0 {
                        for k in 0..120 {
                            if count_stats {
                                self.stats.rs_corrected_bits += (self.sf[j + s * k] ^ cw[k]).count_ones() as u64;
                            }
                            self.sf[j + s * k] = cw[k];
                        }
                    }
                    if count_stats {
                        self.stats.rs_corrected_bytes += n as u64;
                    }
                }
                None => {
                    failed.push(j);
                    if count_stats {
                        self.stats.rs_uncorrectable += 1;
                    }
                }
            }
            if count_stats {
                self.stats.rs_codewords += 1;
            }
        }
        failed
    }

    /// Feed one logical frame (bitrate * 3 bytes); `on_au` receives the access
    /// units of every complete superframe.
    pub fn push(&mut self, frame: &[u8], on_au: impl FnMut(AacFormat, AccessUnit)) {
        self.push_soft(frame, None, None, on_au);
    }

    /// `push_soft` without competing decodings.
    pub fn push_with_margins(&mut self, frame: &[u8], margins: Option<&[u16]>, on_au: impl FnMut(AacFormat, AccessUnit)) {
        self.push_soft(frame, margins, None, on_au);
    }

    /// `push` with how sure the Viterbi decoder was of each byte of the frame
    /// (Viterbi::decode_reliable) and its competing decodings (list Viterbi):
    /// codewords Reed-Solomon cannot correct are tried again with their least
    /// sure bytes erased, then with the competing decodings put in.
    pub fn push_soft(
        &mut self,
        frame: &[u8],
        margins: Option<&[u16]>,
        fixes: Option<&[ByteFix]>,
        mut on_au: impl FnMut(AacFormat, AccessUnit),
    ) {
        if frame.len() != self.frame_len {
            return;
        }
        if self.window.len() == 5 * self.frame_len {
            self.window.drain(..self.frame_len);
            self.window_margins.drain(..self.frame_len);
            self.window_fixes.pop_front();
        }
        self.window_fixes.push_back(fixes.map(|f| f.to_vec()).unwrap_or_default());
        self.window.extend_from_slice(frame);
        match margins {
            Some(m) if m.len() == frame.len() => self.window_margins.extend_from_slice(m),
            _ => self.window_margins.extend(std::iter::repeat_n(u16::MAX, frame.len())),
        }
        self.frames += 1;
        if self.window.len() < 5 * self.frame_len {
            return;
        }
        if self.synced && self.frames % 5 != 0 {
            return;
        }
        self.sf.copy_from_slice(&self.window);
        self.margins.copy_from_slice(&self.window_margins);
        let mut found = check_firecode(&self.sf);
        if !found {
            // errors in the header may be correctable
            let failed = self.rs_correct(false);
            found = check_firecode(&self.sf);
            if !found {
                found = self.erasure_correct(&failed, false) && check_firecode(&self.erased);
            }
        }
        if !found {
            if std::env::var("SFDEBUG").is_ok() {
                eprintln!("SF {} firecode fail synced={} frames {}", self.stats.superframes, self.synced, self.frames);
            }
            if self.synced {
                self.fails += 1;
                if self.fails > 3 {
                    self.synced = false;
                    self.stats.sync_losses += 1;
                }
            }
            if !self.synced {
                return;
            }
            // keep the superframe grid but drop this one; its access units are
            // reported as lost so the audio timeline stays continuous
            self.stats.superframes += 1;
            if let Some(f) = self.format {
                self.stats.au_errors += f.num_aus() as u64;
                for _ in 0..f.num_aus() {
                    on_au(f, AccessUnit { data: &[], crc_ok: false });
                }
            }
            return;
        }
        if !self.synced {
            self.synced = true;
            self.frames = 5;
        }
        self.fails = 0;
        self.sf.copy_from_slice(&self.window);
        let failed = self.rs_correct(true);
        let erased = self.erasure_correct(&failed, true);
        self.stats.superframes += 1;

        // the header as corrected, else with erasures, else as received
        let mut head = [0u8; 11];
        let src = if check_firecode(&self.sf) {
            &self.sf
        } else if erased && check_firecode(&self.erased) {
            &self.erased
        } else {
            &self.window
        };
        head.copy_from_slice(&src[..11]);
        let h = head[2];
        let format =
            AacFormat { dac_48k: h & 0x40 != 0, sbr: h & 0x20 != 0, stereo: h & 0x10 != 0, ps: h & 0x08 != 0, mpeg_surround: h & 0x07 };
        self.format = Some(format);
        let num = format.num_aus();
        let mut starts = [0usize; 7];
        starts[0] = match num {
            2 => 5,
            3 => 6,
            4 => 8,
            _ => 11,
        };
        // 12 bit AU start addresses from byte 3
        for n in 1..num {
            let bit = (n - 1) * 12;
            let byte = 3 + bit / 8;
            let v = ((head[byte] as usize) << 8) | head[byte + 1] as usize;
            starts[n] = if bit % 8 == 0 { v >> 4 } else { v & 0x0FFF };
        }
        let data_len = self.frame_len / 24 * 110;
        starts[num] = data_len;
        for n in 0..num {
            let (a, b) = (starts[n], starts[n + 1]);
            if a >= b || b > data_len || b - a < 2 {
                self.stats.au_errors += 1;
                on_au(format, AccessUnit { data: &[], crc_ok: false });
                continue;
            }
            let mut au = &self.sf[a..b];
            let mut ok = check_crc16(au);
            // (an access unit the erasures put right; one right already stays,
            // as erasures may also have spoilt some of its bytes)
            if !ok && erased && check_crc16(&self.erased[a..b]) {
                au = &self.erased[a..b];
                ok = true;
                self.stats.au_from_erasures += 1;
            }
            if !ok && std::env::var("SFDEBUG").is_ok() {
                eprintln!("SF {} AU {} CRC error (frames {})", self.stats.superframes, n, self.frames);
            }
            if ok {
                self.stats.au_ok += 1;
            } else {
                self.stats.au_errors += 1;
            }
            on_au(format, AccessUnit { data: &au[..au.len() - 2], crc_ok: ok });
        }
    }

    pub fn is_synced(&self) -> bool {
        self.synced
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crc::{crc16_ccitt, firecode};

    /// A superframe of 32 kbit/s (5 x 96 bytes): HE-AAC, two access units with
    /// their CRCs, the fire code and the Reed-Solomon parity of its 4 codewords.
    fn superframe() -> Vec<u8> {
        let mut sf = vec![0u8; 480];
        for (i, b) in sf.iter_mut().enumerate().take(440).skip(5) {
            *b = (i * 73 % 251) as u8;
        }
        sf[2] = 0x30; // 32 kHz, SBR, stereo
        sf[3] = (220 >> 4) as u8; // second access unit at 220
        sf[4] = ((220 & 0xF) << 4) as u8;
        for (a, b) in [(5, 220), (220, 440)] {
            let c = crc16_ccitt(&sf[a..b - 2]);
            sf[b - 2] = (c >> 8) as u8;
            sf[b - 1] = c as u8;
        }
        let f = firecode(&sf[2..11]);
        sf[0] = (f >> 8) as u8;
        sf[1] = f as u8;
        let rs = ReedSolomon::new();
        for j in 0..4 {
            let mut cw = [0u8; 120];
            for k in 0..110 {
                cw[k] = sf[j + 4 * k];
            }
            rs.encode(&mut cw);
            for k in 110..120 {
                sf[j + 4 * k] = cw[k];
            }
        }
        sf
    }

    #[test]
    fn a_codeword_past_reed_solomon_is_read_with_its_least_sure_bytes_erased() {
        let sf = superframe();
        // 7 wrong bytes in one codeword: 2 more than Reed-Solomon corrects alone
        let hit = [20usize, 30, 40, 60, 70, 90, 100].map(|k| 1 + 4 * k);
        let mut bad = sf.clone();
        for &i in &hit {
            bad[i] ^= 0xA5;
        }
        let mut margins = vec![1000u16; bad.len()];
        for &i in &hit {
            margins[i] = 3;
        }
        // (and a right byte the decoder was unsure of)
        margins[1 + 4 * 5] = 4;
        let run = |m: Option<&[u16]>| {
            let mut d = SuperframeDecoder::new(32);
            let mut got = Vec::new();
            for f in 0..5 {
                d.push_with_margins(&bad[f * 96..(f + 1) * 96], m.map(|m| &m[f * 96..(f + 1) * 96]), |_, au| {
                    got.push((au.crc_ok, au.data.to_vec()))
                });
            }
            (got, d.stats)
        };
        let (plain, _) = run(None);
        assert_eq!(plain.len(), 2);
        assert!(plain.iter().all(|(ok, _)| !ok));
        let (fixed, stats) = run(Some(&margins));
        assert_eq!(fixed.len(), 2);
        assert!(fixed.iter().all(|(ok, _)| *ok));
        assert_eq!(fixed[0].1, sf[5..218]);
        assert_eq!(fixed[1].1, sf[220..438]);
        assert_eq!((stats.rs_erasure_codewords, stats.au_from_erasures), (1, 2));
    }

    #[test]
    fn a_codeword_past_erasures_is_read_with_competing_decodings_put_in() {
        let sf = superframe();
        // 8 wrong bytes in codeword 1 (sf index 1 + 4 k), none of them less sure
        // than the others: erasures alone do not find them
        let ks = [20usize, 22, 30, 40, 60, 70, 80, 90];
        let mut bad = sf.clone();
        for &k in &ks {
            bad[1 + 4 * k] ^= 0x5A;
        }
        let margins = vec![1000u16; bad.len()];
        // competing decodings by frame: two right ones (two wrong bytes each)
        // and decoys, closer calls than some of the right ones
        let at = |p: usize| (p % 96) as u32;
        let mut fixes: Vec<Vec<ByteFix>> = vec![Vec::new(); 5];
        fixes[0].push(ByteFix { margin: 7, bytes: vec![(at(81), 0x5A), (at(89), 0x5A)] });
        fixes[1].push(ByteFix { margin: 8, bytes: vec![(at(121), 0x5A), (at(161), 0x5A)] });
        fixes[2].push(ByteFix { margin: 5, bytes: vec![(at(201), 0x11)] });
        fixes[3].push(ByteFix { margin: 6, bytes: vec![(at(305), 0x22)] });
        fixes[4].push(ByteFix { margin: 30, bytes: vec![(at(405), 0x33)] });
        fixes[4].push(ByteFix { margin: 31, bytes: vec![(at(409), 0x44)] });
        let run = |with: bool| {
            let mut d = SuperframeDecoder::new(32);
            let mut got = Vec::new();
            for f in 0..5 {
                let fx = with.then_some(fixes[f].as_slice());
                d.push_soft(&bad[f * 96..(f + 1) * 96], Some(&margins[f * 96..(f + 1) * 96]), fx, |_, au| {
                    got.push((au.crc_ok, au.data.to_vec()))
                });
            }
            (got, d.stats)
        };
        let (plain, _) = run(false);
        assert!(plain.iter().all(|(ok, _)| !ok));
        let (fixed, stats) = run(true);
        assert!(fixed.iter().all(|(ok, _)| *ok), "{stats:?}");
        assert_eq!(fixed[0].1, sf[5..218]);
        assert_eq!(fixed[1].1, sf[220..438]);
        assert_eq!(stats.rs_list_codewords, 1);
    }

    #[test]
    fn a_clean_superframe_is_read_as_before() {
        let sf = superframe();
        let mut d = SuperframeDecoder::new(32);
        let mut got = Vec::new();
        for f in 0..5 {
            d.push(&sf[f * 96..(f + 1) * 96], |_, au| got.push(au.crc_ok));
        }
        assert_eq!(got, [true, true]);
        assert_eq!(d.stats.rs_uncorrectable, 0);
    }
}
