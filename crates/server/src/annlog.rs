//! The log of announcements (FIG 0/19) the main receiver saw switched on:
//! when one began and ended, its types, its sub-channel and station, on which
//! multiplex. The last MAX entries in memory (gone with a restart); the pages
//! get all of them when they connect and again at each change. Not while the
//! receiver scans the band: a scan only passes by.

use magicdab_dab::ensemble::Ensemble;
use magicdab_dab::tables::ANNOUNCEMENT_TYPES;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::VecDeque;

const MAX: usize = 200;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub start: i64,
    /// None: on air now.
    pub end: Option<i64>,
    pub channel: String,
    pub eid: u16,
    pub ensemble: String,
    pub cluster: u8,
    pub types: Vec<&'static str>,
    pub subch: u8,
    /// The station of the sub-channel when it began.
    pub service: Option<String>,
}

#[derive(Default)]
pub struct AnnLog {
    entries: VecDeque<Entry>,
}

impl AnnLog {
    /// What the main receiver hears now on `channel` (`ens` None: nothing, or
    /// a scan, so every open entry ends). True when the log changed.
    pub fn observe(&mut self, channel: Option<&str>, ens: Option<&Ensemble>, now: i64) -> bool {
        let mut changed = false;
        let eid = ens.and_then(|e| e.eid);
        // the open ones that are not on air any more (or not in the same way) end
        for e in self.entries.iter_mut().filter(|e| e.end.is_none()) {
            let on = match (channel, ens, eid) {
                (Some(ch), Some(ens), Some(eid)) => {
                    ch == e.channel
                        && eid == e.eid
                        && ens.announcements.get(&e.cluster).is_some_and(|a| a.subch_id == e.subch && types_of(a.asw) == e.types)
                }
                _ => false,
            };
            if !on {
                e.end = Some(now);
                changed = true;
            }
        }
        let (Some(ch), Some(ens), Some(eid)) = (channel, ens, eid) else { return changed };
        for a in ens.announcements.values() {
            let types = types_of(a.asw);
            let open = self.entries.iter().any(|e| {
                e.end.is_none() && e.channel == ch && e.eid == eid && e.cluster == a.cluster && e.subch == a.subch_id && e.types == types
            });
            if open {
                continue;
            }
            let service = ens.component_for_subchannel(a.subch_id).and_then(|(s, _)| s.label.as_ref()).map(|l| l.text.trim().to_string());
            self.entries.push_back(Entry {
                start: now,
                end: None,
                channel: ch.to_string(),
                eid,
                ensemble: ens.label.as_ref().map(|l| l.text.trim().to_string()).unwrap_or_default(),
                cluster: a.cluster,
                types,
                subch: a.subch_id,
                service,
            });
            if self.entries.len() > MAX {
                self.entries.pop_front();
            }
            changed = true;
        }
        changed
    }

    /// The message to the pages: the whole log, the oldest first.
    pub fn json(&self) -> Value {
        json!({"type": "annLog", "entries": self.entries})
    }
}

/// The types of an announcement switching flag field (ASw), as view.rs names them.
fn types_of(asw: u16) -> Vec<&'static str> {
    (0..11).filter(|b| asw & (1 << b) != 0).map(|b| ANNOUNCEMENT_TYPES[b as usize]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use magicdab_dab::ensemble::AnnouncementSwitch;

    fn ens(anns: &[(u8, u16, u8)]) -> Ensemble {
        let mut e = Ensemble { eid: Some(0x1001), ..Default::default() };
        for &(cluster, asw, subch_id) in anns {
            e.announcements.insert(cluster, AnnouncementSwitch { cluster, asw, new_flag: true, subch_id, region: None });
        }
        e
    }

    #[test]
    fn an_announcement_begins_and_ends() {
        let mut log = AnnLog::default();
        assert!(!log.observe(Some("5A"), Some(&ens(&[])), 100));
        // a traffic announcement on sub-channel 3: one open entry, once
        assert!(log.observe(Some("5A"), Some(&ens(&[(1, 0b10, 3)])), 110));
        assert!(!log.observe(Some("5A"), Some(&ens(&[(1, 0b10, 3)])), 120));
        assert_eq!((log.entries.len(), log.entries[0].types.clone(), log.entries[0].end), (1, vec![ANNOUNCEMENT_TYPES[1]], None));
        // over: it ends; another one on the same cluster is a new entry
        assert!(log.observe(Some("5A"), Some(&ens(&[])), 150));
        assert_eq!(log.entries[0].end, Some(150));
        assert!(log.observe(Some("5A"), Some(&ens(&[(1, 0b1, 4)])), 160));
        assert_eq!(log.entries.len(), 2);
        // a scan or another channel ends what was open
        assert!(log.observe(Some("5A"), None, 170));
        assert_eq!(log.entries[1].end, Some(170));
        assert!(!log.observe(Some("5A"), None, 180));
    }

    #[test]
    fn the_log_keeps_the_last_ones() {
        let mut log = AnnLog::default();
        for i in 0..(MAX as i64 + 5) {
            log.observe(Some("5A"), Some(&ens(&[(1, 0b10, 3)])), i * 2);
            log.observe(Some("5A"), Some(&ens(&[])), i * 2 + 1);
        }
        assert_eq!(log.entries.len(), MAX);
        assert_eq!(log.entries[0].start, 10);
    }
}
