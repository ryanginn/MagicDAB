//! The radio thread's answers to the REST API (api.rs): the same objects as
//! the web interface gets, without its `type` field.

use super::*;

/// What a caller of the API asks (its token was checked for the scope).
#[derive(Debug)]
pub enum ApiRequest {
    Status,
    Channels,
    Sources,
    SetSource {
        channel: String,
        url: String,
        who: String,
    },
    RemoveSource {
        channel: String,
        who: String,
    },
    Ensemble,
    Services {
        all: bool,
    },
    Service {
        sid: u32,
    },
    Slide {
        sid: u32,
    },
    Logo {
        sid: u32,
    },
    Signal,
    Tii,
    /// `admin`: a token of the admin level; below it, the channels the
    /// settings allow listeners (Settings > Access) bind the call as they
    /// bind a listener with the tuning password.
    Tune {
        channel: Option<String>,
        sid: Option<u32>,
        who: String,
        admin: bool,
    },
    Scan {
        start: bool,
        who: String,
        admin: bool,
    },
}

#[derive(Clone)]
pub enum ApiReply {
    Json(u16, Value),
    Bytes(String, Arc<Vec<u8>>),
    /// A file the caller's side reads (not the radio thread).
    File(String, std::path::PathBuf),
}

fn error(code: u16, message: &str) -> ApiReply {
    ApiReply::Json(code, json!({ "error": message }))
}

fn ok(v: Value) -> ApiReply {
    ApiReply::Json(200, v)
}

/// The JSON of a message for the interface without its `type`.
fn untyped(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.remove("type");
    }
    v
}

impl Radio {
    pub(super) fn on_api(&mut self, req: ApiRequest) -> ApiReply {
        match req {
            ApiRequest::Status => ok(self.api_status()),
            ApiRequest::Channels => {
                let mapped = &self.settings.channel_maps;
                let list: Vec<Value> = magicdab_dab::consts::channels(self.settings.cable_channels)
                    .iter()
                    .map(|(n, f)| {
                        let source = mapped.iter().find(|m| m.channel.eq_ignore_ascii_case(n)).map(|m| source_kind(&m.url));
                        json!({"name": n, "frequency": f, "source": source.unwrap_or(if self.has_tuner() { "tuner" } else { "none" })})
                    })
                    .collect();
                ok(json!(list))
            }
            ApiRequest::Sources => ok(json!(self.settings.channel_maps)),
            ApiRequest::SetSource { channel, url, who } => {
                let channel = channel.to_uppercase();
                if channel_frequency(&channel).is_none() {
                    return error(400, "no such channel");
                }
                let url = url.trim().to_string();
                if etiinput::Source::parse(&url).is_none() && !url.starts_with("file:") {
                    return error(400, "the address is no edi+tcp://host:port, eti+tcp://host:port or file:// source");
                }
                let mut maps = self.settings.channel_maps.clone();
                maps.retain(|m| !m.channel.eq_ignore_ascii_case(&channel));
                maps.push(config::ChannelMap { channel: channel.clone(), url: url.clone() });
                maps.sort_by_key(|m| channel_frequency(&m.channel).unwrap_or(0));
                self.apply_settings(0, &json!({ "channelMaps": maps }));
                // (refused by the settings: a file that is no recording)
                match self.settings.channel_maps.iter().find(|m| m.channel == channel) {
                    Some(m) if m.url == url => {
                        log::info!("API ({who}): channel {channel} from {url}");
                        ok(json!(m))
                    }
                    _ => error(400, "not taken (a file must be an IQ recording of the data folder)"),
                }
            }
            ApiRequest::RemoveSource { channel, who } => {
                if !self.settings.channel_maps.iter().any(|m| m.channel.eq_ignore_ascii_case(&channel)) {
                    return error(404, "the channel has no source of its own");
                }
                let maps: Vec<config::ChannelMap> =
                    self.settings.channel_maps.iter().filter(|m| !m.channel.eq_ignore_ascii_case(&channel)).cloned().collect();
                self.apply_settings(0, &json!({ "channelMaps": maps }));
                log::info!("API ({who}): channel {} from the tuner again", channel.to_uppercase());
                ApiReply::Json(204, Value::Null)
            }
            ApiRequest::Ensemble => {
                let m = self.ensemble_message();
                match m {
                    hub::Out::Text(t) => ok(untyped(serde_json::from_str(&t).unwrap_or_default())),
                    _ => ok(json!({})),
                }
            }
            ApiRequest::Services { all } => {
                if all {
                    return ok(untyped(self.service_list_json()));
                }
                let ch = self.channel.as_deref();
                let ens = view::ensemble(&self.ensemble, &self.labels, ch, self.frequency);
                let list: Vec<Value> =
                    ens["services"].as_array().map(|l| l.iter().map(|s| self.with_live(s.clone())).collect()).unwrap_or_default();
                ok(json!(list))
            }
            ApiRequest::Service { sid } => match self.ensemble.services.get(&sid) {
                Some(s) => {
                    let v = view::service(&self.ensemble, &self.labels, s);
                    ok(self.with_live(v))
                }
                None => error(404, "no such service on the multiplex received now"),
            },
            ApiRequest::Slide { sid } => {
                let key = ServiceKey { sid, scids: 0 };
                match self.services.get(&key).and_then(|s| s.slide.clone().or_else(|| s.vis_slide.clone())) {
                    Some((meta, data)) => ApiReply::Bytes(meta["mime"].as_str().unwrap_or("image/jpeg").to_string(), data),
                    None => error(404, "no slide of this service (yet)"),
                }
            }
            ApiRequest::Logo { sid } => {
                let ecc = self.ensemble.services.get(&sid).and_then(|s| s.ecc).or(self.ensemble.ecc).unwrap_or(0);
                // (the file read by the caller's side, not here)
                match self.spi.best_logo(sid, ecc) {
                    Some((file, mime)) => ApiReply::File(mime, self.spi.file_path(&file)),
                    None => error(404, "no logo of this service"),
                }
            }
            ApiRequest::Signal => ok(untyped(self.signal_json())),
            ApiRequest::Tii => ok(untyped(self.tii_json())),
            ApiRequest::Tune { channel, sid, who, admin } => self.api_tune(channel, sid, &who, admin),
            ApiRequest::Scan { start, who, admin } => {
                if !start {
                    if self.scan.is_some() {
                        log::info!("API ({who}): scan stopped");
                        self.stop_scan();
                        self.idle_since = None;
                    }
                    return ok(json!({ "scanning": false }));
                }
                if self.fixed_channel.is_some() {
                    return error(409, "the receiver stays on its channel (--channel)");
                }
                if self.scan.is_none() {
                    // (below admin: the channels listeners may tune, Settings > Access)
                    let only = if admin { Vec::new() } else { self.settings.access.allowed_channels.clone() };
                    if !self.start_scan_with(false, None, None, only) {
                        return error(503, "no receiver to scan with");
                    }
                    if let Some(s) = self.scan.as_mut() {
                        s.privileged = true;
                    }
                    log::info!("API ({who}): band scan started");
                }
                ok(json!({ "scanning": true }))
            }
        }
    }

    fn api_status(&self) -> Value {
        let mut v = untyped(self.state_json());
        v["version"] = json!(VERSION);
        v["uptime"] = json!(crate::api::uptime());
        v["stationName"] = json!(self.settings.station_name);
        v["ensemble"] = match self.ensemble.eid {
            Some(eid) => json!({
                "eid": format!("{eid:04X}"),
                "ecc": self.ensemble.ecc.map(|e| format!("{e:02X}")),
                "label": self.ensemble.label.as_ref().map(|l| l.text.clone()),
                "services": self.ensemble.services.len(),
            }),
            None => Value::Null,
        };
        v["signal"] = untyped(self.signal_json());
        v
    }

    fn has_tuner(&self) -> bool {
        !matches!(self.settings.device, DeviceConfig::None)
    }

    /// A service of the ensemble view with what is decoded of it now: its
    /// DLS, slide, audio format and errors.
    fn with_live(&self, mut v: Value) -> Value {
        let sid = v["sid"].as_u64().unwrap_or(0) as u32;
        let key = ServiceKey { sid, scids: 0 };
        let st = self.services.get(&key);
        v["dls"] = st.and_then(|s| s.dls.as_ref()).map(|d| untyped(dls_json(key, d))).unwrap_or(Value::Null);
        v["slide"] = st
            .and_then(|s| s.slide.as_ref().or(s.vis_slide.as_ref()))
            .map(|(meta, data)| json!({"mime": meta["mime"], "contentName": meta["contentName"], "size": data.len(), "received": meta["received"]}))
            .unwrap_or(Value::Null);
        v["format"] = st.and_then(|s| s.format.as_ref()).map(|(f, b)| untyped(format_json(key, f, *b))).unwrap_or(Value::Null);
        v["stats"] = st.and_then(|s| s.stats.as_ref()).map(|s| untyped(stats_json(key, s))).unwrap_or(Value::Null);
        v["main"] = json!(self.main_service.is_some_and(|m| m.sid == sid));
        v
    }

    /// Tunes the main receiver (`channel`) and makes `sid` its station, as a
    /// listener with the tuning password would (an admin token: as the admin).
    fn api_tune(&mut self, channel: Option<String>, sid: Option<u32>, who: &str, admin: bool) -> ApiReply {
        let channel = channel.map(|c| c.to_uppercase());
        if channel.is_none() && sid.is_none() {
            return error(400, "channel or sid needed");
        }
        if let Some(ch) = channel.as_deref() {
            if channel_frequency(ch).is_none() {
                return error(400, "no such channel");
            }
            if self.fixed_channel.as_deref().is_some_and(|f| !f.eq_ignore_ascii_case(ch)) {
                return error(409, "the receiver stays on its channel (--channel)");
            }
            if !admin && !crate::access::channel_allowed(&self.settings.access.allowed_channels, ch) {
                return error(403, "listeners may not tune to this channel (Settings > Access); an admin token may");
            }
        }
        let other = channel.as_deref().filter(|ch| Some(*ch) != self.channel.as_deref());
        if let Some(ch) = other {
            if self.scan.is_some() {
                self.stop_scan();
            }
            self.idle_since = None;
            log::info!("API ({who}): tunes to {ch}");
            if !self.tune(ch) {
                return error(409, "cannot tune to this channel (cable channels off, or no receiver)");
            }
            self.main_service = None;
            for id in self.hub.ids_in(0) {
                self.hub.update(id, |c| c.service = None);
            }
        }
        if let Some(sid) = sid {
            let key = ServiceKey { sid, scids: 0 };
            // (tuned just now: the ensemble comes in a moment, the station is taken as it is)
            if other.is_none() && self.ensemble.eid.is_some() && !self.ensemble.services.contains_key(&sid) {
                return error(404, "no such service on the multiplex received now");
            }
            self.main_service = Some(key);
            self.settings.last_service = Some(sid);
            self.settings_dirty = true;
            if other.is_some() || self.dongle_active() {
                for id in self.hub.ids_in(0) {
                    self.hub.update(id, |c| c.service = Some(key));
                }
                self.hub.broadcast_main(text(&json!({"type": "select", "sid": sid, "scids": 0, "reason": "tuned"})));
            }
            log::info!("API ({who}): main station {}", self.service_name(sid));
        }
        self.update_decoding();
        self.broadcast_state();
        ok(json!({ "channel": self.channel, "mainService": self.main_service.map(|k| k.sid) }))
    }
}

/// The kind of a channel's source: "edi", "eti" or "file".
fn source_kind(url: &str) -> &'static str {
    let u = url.trim().to_ascii_lowercase();
    if u.starts_with("edi") || u.starts_with("tcp") {
        "edi"
    } else if u.starts_with("eti") {
        "eti"
    } else if u.starts_with("file") {
        "file"
    } else {
        "other"
    }
}
