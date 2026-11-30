# MagicDAB inside another program

Another program, for example a multiplexer that shows MagicDAB as its
monitor, can run MagicDAB beside itself and put its interface under a path
of its own web server (`https://mux.example/listen/`), with its own login.
Three settings of the environment do it:

| Setting | What it does |
| --- | --- |
| `MAGICDAB_BASE_PATH=/listen` (or `--base-path /listen`) | for a reverse proxy that passes the whole path on: `/listen/…` is served as `/…`, `/listen` sends the browser to `/listen/` |
| `MAGICDAB_PROXY_TOKEN=<secret, 32+ characters>` | a connection with the header `X-MagicDAB-Proxy-Token: <the same secret>` is the admin's, without a password |
| `MAGICDAB_EMBEDDED=1` | no setup wizard, server map, chat, tunnel or updates of its own |

## Under a path

The interface uses addresses relative to its page (its files, `ws`,
`audio/<SId>`, `chat`, `stream/<SId>`), so it works under any path as long
as the page address ends with `/`.

A proxy that takes the prefix off needs nothing in MagicDAB; nginx:

```nginx
location = /listen { return 301 /listen/; }
location /listen/ {
    proxy_pass http://127.0.0.1:3222/;          # the "/" takes /listen off
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;     # ws, audio/<SId>, chat
    proxy_set_header Connection $connection_upgrade;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-Prefix /listen;
    proxy_buffering off;                        # stream/<SId>
}
```

A proxy that passes `/listen/…` on as it is: start MagicDAB with
`MAGICDAB_BASE_PATH=/listen`. The plain paths keep working beside it.

`X-Forwarded-Prefix` (or the base path) only goes into the addresses of the
link preview (`og:url`, `og:image`).

## Logged in by the program in front

With `MAGICDAB_PROXY_TOKEN` set, the program in front adds
`X-MagicDAB-Proxy-Token: <secret>` to the requests of its logged in users,
the WebSocket upgrade of `ws` among them: such a page is the admin's at once
(settings, tuning, everything), and the log says
`logged in as admin by the program in front`.

- The program in front must remove `X-MagicDAB-Proxy-Token` from the
  requests that come from browsers, and add it only for its own users.
- A page of another site, opened by a user of the program in front, can open
  a WebSocket to it too, with that user's cookie. MagicDAB makes a
  connection with the secret the admin only when its `Origin` is that of
  the page (the host in `X-Forwarded-Host` or `Host`, so pass the public host
  on) or missing; otherwise it is a guest, and the log says so. The program
  in front should still check `Origin` on the upgrade itself and give its
  login cookie `SameSite=Lax` or `Strict`.
- It is a secret and not a trusted address on purpose: the tunnel of
  MagicDAB comes from 127.0.0.1 too.
- A secret shorter than 32 characters is not taken (the log says so).

## Embedded

`MAGICDAB_EMBEDDED=1` keeps off what belongs to the program in front: the
setup wizard (it sets MagicDAB up), the server map, the chat, the tunnel
(the Tunnel tab is hidden) and updates of its own (it brings the new
version).

## Sound for a player of its own

`stream/<SId>` (also `.opus`, `.ogg`) is an Icecast style stream, Ogg Opus,
that an `<audio>` element plays; with `Icy-MetaData: 1` the DLS comes as the
title. It needs Settings > Receiver > Streams on (`streams.enabled`, at most
`streams.max` at a time).

## In a Docker image of its own

The program and its interface can be copied from the MagicDAB image
(Debian trixie, glibc 2.41 or newer):

```dockerfile
COPY --from=ghcr.io/techkrzysiek/magicdab:0.3.N /usr/local/bin/magicdab /usr/local/bin/magicdab
COPY --from=ghcr.io/techkrzysiek/magicdab:0.3.N /usr/share/magicdab/web /usr/share/magicdab/web
RUN apt-get update && apt-get install -y --no-install-recommends \
      librtlsdr0 libhackrf0 libusb-1.0-0 libopus0 libasound2t64 ca-certificates tzdata \
    && rm -rf /var/lib/apt/lists/*
ENV MAGICDAB_WEB_ROOT=/usr/share/magicdab/web MAGICDAB_DATA_DIR=/data/magicdab MAGICDAB_LISTEN=127.0.0.1:3222
```

Name a version (`0.3.N`), not `latest`: the program in front then decides
when MagicDAB changes. `frpc` (`/usr/local/bin/frpc`) is only for the
tunnel, which an embedded MagicDAB does not use.
