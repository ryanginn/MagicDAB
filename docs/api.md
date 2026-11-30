# REST API

MagicDAB answers scripts and other programs at `/api/v1/` in JSON: the
receiver's state and signal, the multiplex and its stations (DLS, slides,
logos), TII, tuning and the sources of the channels.

The full description is at `/api/v1/openapi.json`. **Settings > API > Swagger
UI** (`/api-docs.html`) shows it with every field and tries the calls.

## Tokens

Every call needs a token. Make one in **Settings > API** with a name and a
level:

| Level | May |
| --- | --- |
| Read | state, signal, TII, channels, multiplex, stations, slides, logos |
| Read and tune | also tune the main receiver, choose its station, start and stop a scan |
| Full | also feed channels from EDI/ETI streams or recordings (`/sources`) |

The secret (`mdab_…`) is shown once, when the token is made; MagicDAB keeps
only its SHA-256 (`data/api-tokens.json`). The list shows when and from where
each token was last used; deleting a token ends its access at once.

```sh
curl -H "Authorization: Bearer mdab_…" http://radio.local:3222/api/v1/status
```

**Settings > API > Read without a token** (off by default) opens the reading
to anyone who knows the address: state, signal, TII, channels, multiplex,
stations, slides and logos. Tuning, scans and the sources still
need a token. On a private server (Settings > Access, "public server" off)
the switch does nothing: its gate shows nothing without a password.

A token of the level "Read and tune" tunes only to the channels listeners
may tune (Settings > Access), as a listener with the tuning password; an
admin token to every channel.

Limits: at most 10 calls a second for each token and each address (more:
429), and at most 4 calls waiting for the receiver at once (more: 503, try
again a moment later), so that a script cannot take the sound from the
listeners. Answers of the whole multiplex (`/status`, `/services`,
`/ensemble` and the like) are the same for a second.
Refused calls are in the log, at most once a minute for an address.

The program in front of an embedded MagicDAB may use its proxy secret
instead (`X-MagicDAB-Proxy-Token`, [embedding.md](embedding.md)).

## Endpoints

| | |
| --- | --- |
| `GET /status` | version, uptime, channel, input device, ensemble, main station, listeners, scan, signal |
| `GET /signal` | sync, SNR, frequency offset, FIC errors, gain, RF level |
| `GET /tii` | TII codes heard, with the transmitters the list knows |
| `GET /channels` | the channels and where each comes from (tuner, edi, eti, file) |
| `POST /tune` | `{"channel": "11D", "sid": "4C7E"}`: tune the main receiver, choose its station |
| `POST /scan` | `{"action": "start"}` or `"stop"` |
| `GET /ensemble` | the multiplex received now: labels, stations, sub-channels, FI, linking |
| `GET /services` | its stations with DLS, slide, format, errors; `?all=true`: the whole station list |
| `GET /services/{sid}` | one station |
| `GET /services/{sid}/slide` | the slide shown now (JPEG/PNG) |
| `GET /services/{sid}/logo` | the station's logo |
| `GET /sources` | channels fed by a stream or a recording |
| `PUT /sources/{channel}` | `{"url": "edi+tcp://host:port"}`: feed a channel from it |
| `DELETE /sources/{channel}` | the channel from the tuner again |

Sound: `/stream/<SId>.opus` (Settings > Receiver > Streams on) is an Ogg Opus
stream with the DLS as ICY title.
