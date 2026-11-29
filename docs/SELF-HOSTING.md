# Running your own sync server

`housewright-server` is one program with no other services: it keeps a
SQLite file and a folder of encrypted files. It stores and relays only data
it cannot read (see [SECURITY.md](SECURITY.md)). There are no accounts:
devices are identified by their keys.

You need a machine that your phones can reach (a small VPS, a home server
with a domain name, a Raspberry Pi) and, for anything beyond your own
computer, HTTPS. The app refuses plain `http://` addresses except
`localhost` (D-96).

## 1. Build or get the binary

```sh
git clone https://github.com/holdTheDoorHoid/housewright
cd housewright
cargo build --release --locked -p housewright-server
sudo install target/release/housewright-server /usr/local/bin/
```

## 2. Run it with systemd, behind Caddy (recommended)

Caddy gets and renews a TLS certificate by itself.

```sh
sudo useradd --system --home /var/lib/housewright housewright
sudo cp crates/server/deploy/housewright-server.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now housewright-server
```

`/etc/caddy/Caddyfile`:

```
housewright.example.org {
    reverse_proxy 127.0.0.1:8787
}
```

```sh
sudo systemctl reload caddy
curl https://housewright.example.org/v1/health
```

In the app: Settings, Sync and devices, "Your own server", type
`https://housewright.example.org` and the registration token the server
printed when it started (`journalctl -u housewright-server`, or the file
`registration-token` in the data folder).

The service file asks for room for many slow connections
(`LimitNOFILE=65536`); keep that line if you write your own. The server
now cuts a connection that sends nothing for 15 seconds, a request body
that stalls for 30 seconds, and a whole request after 5 minutes (1 hour for
a file upload); a slow but moving upload is never cut. Behind your own proxy,
set the proxy's timeouts above those, or leave body timing to the server.

With nginx instead, proxy to `127.0.0.1:8787`, pass
`X-Forwarded-For`, and set `client_max_body_size 30m;` (files can be up to
26 MB). If your proxy serves the app under a path that it does not strip
(`https://example.org/housewright/`), start the server with
`--base-path /housewright`.

## 3. Or serve HTTPS directly

```sh
housewright-server --listen 0.0.0.0:8443 --data-dir /var/lib/housewright \
  --tls-cert /etc/housewright/fullchain.pem --tls-key /etc/housewright/privkey.pem
```

## 4. Or with Docker

From the first tagged release on, every release publishes a ready-made image
(D-315). Use an exact version, not `latest`, so an update is your choice:

```sh
docker pull ghcr.io/holdthedoorhoid/housewright-server:1.0.0
docker run -d --name housewright --ulimit nofile=65536:65536 \
  -e HW_BEHIND_PROXY=true \
  -p 127.0.0.1:8787:8787 -v hw-data:/data ghcr.io/holdthedoorhoid/housewright-server:1.0.0
```

Each image carries a build provenance attestation: proof that GitHub built it
from this repository's tagged source. To check it (needs the `gh` command):

```sh
gh attestation verify oci://ghcr.io/holdthedoorhoid/housewright-server:1.0.0 \
  --owner holdTheDoorHoid
```

Or build the image yourself from the source:

```sh
docker build -f crates/server/deploy/Dockerfile -t housewright-server .
docker run -d --name housewright --ulimit nofile=65536:65536 \
  -e HW_BEHIND_PROXY=true \
  -p 127.0.0.1:8787:8787 -v hw-data:/data housewright-server
```

and put Caddy in front as above. `HW_BEHIND_PROXY=true` is for that proxy:
the image itself trusts no proxy unless told to. With it on, publish the port
only to `127.0.0.1` (or your proxy's network), never to your home network: the
server then believes a proxy's `X-Forwarded-For` from Docker's own networks
(`HW_TRUSTED_PROXY=172.16.0.0/12`), and if your Docker networks use other
ranges you must set `HW_TRUSTED_PROXY` to them (see "The proxy setting" below).
Serving HTTPS from the container itself, with no proxy, leave it out.

## 5. Or as a Home Assistant add-on

D-26 item 4. `integrations/home-assistant/addon/housewright/` packages the
server and the Home Assistant bridge in one add-on, with everything in the
add-on's `/data` (so Home Assistant's backups include it):

| Option | Default | Meaning |
|---|---|---|
| `server` | on | Run `housewright-server` on port 8787 (data in `/data/server`). |
| `bridge` | on | Run `housewright-bridge` for the Housewright integration (data in `/data/bridge`). Its API (port 8788) is only on the add-on network; the log prints its address only. The token is in a file (below), not in the log. |
| `open_registration` | off | As `--open-registration`. Off: the add-on makes a registration token and keeps it in `/data/server/registration-token`; a copy is written to Home Assistant's configuration folder (below). It is no longer printed in the log (D-297). |
| `household_quota_mb` | 2048 | As `--household-quota-mb`. |
| `ssl`, `certfile`, `keyfile` | off, `fullchain.pem`, `privkey.pem` | Serve HTTPS with a certificate from Home Assistant's `/ssl` folder. Without it phones need HTTPS (D-96), so put a proxy with a certificate in front (for example the NGINX Proxy Manager add-on) and use that address in the app. |
| `behind_proxy` | off | "A proxy is in front of the sync server": adds `--behind-proxy`. Leave it off unless a proxy really is in front. With it off behind a proxy, the server sees every phone as the proxy, so the household shares its limits on repeated attempts (nothing is opened up). With it on and no proxy, anyone on your network could forge the address the limits see. |

**Where the tokens are.** The add-on no longer prints either token in its
log (the log is shown to every Home Assistant administrator and is pasted into
bug reports). It writes both, readable by its owner only, into a folder
`housewright/` inside Home Assistant's own configuration folder:
`housewright/bridge-token` (the token the Housewright integration needs) and
`housewright/registration-token` (typed once in the app when you set up sync
against this server). Open them with the File editor, Samba or SSH add-on. When
you add the Housewright integration, leave its token box empty and it reads
`bridge-token` itself. For this the add-on can write to Home Assistant's
configuration folder (`homeassistant_config:rw`); anything that can read that
folder (File editor, Samba, SSH, Home Assistant backups) can read the tokens,
which it could already do for `secrets.yaml`. This is not yet verified under a
real Supervisor (Q-67); if that folder is not mounted, the log says so and points
at the add-on's data folder.

The bridge reaches the server inside the add-on at
`http://127.0.0.1:8787`; when pairing it from Home Assistant, type that as
the sync server (or paste the pairing text from the app, which carries the
app's address).

Status: the files are written and checked for structure
(`integrations/home-assistant/tests/test_files.py`), but the image has not
been built or run on Home Assistant OS yet. Supervisor builds an add-on
from its own folder, which cannot see the Rust sources, so `config.yaml`
names a prebuilt image; building it (from the repository root) and
publishing it are open (Q-12):

```sh
docker build -f integrations/home-assistant/addon/housewright/Dockerfile \
  --build-arg BUILD_FROM=ghcr.io/home-assistant/amd64-base-debian:bookworm \
  -t housewright-addon .
```

## Settings

Every flag also reads an environment variable.

| Flag | Variable | Default | Meaning |
|---|---|---|---|
| `--listen` | `HW_LISTEN` | `127.0.0.1:8787` | Address and port. |
| `--data-dir` | `HW_DATA_DIR` | `./housewright-data` | Database and encrypted files. |
| `--tls-cert`, `--tls-key` | `HW_TLS_CERT`, `HW_TLS_KEY` | none | Serve HTTPS with these PEM files. |
| `--behind-proxy` | `HW_BEHIND_PROXY` | off | Plain HTTP for a local proxy; trusts its `X-Forwarded-For` for rate limits, but only on connections from this machine or from a `--trusted-proxy` range. |
| `--trusted-proxy` | `HW_TRUSTED_PROXY` | none | With `--behind-proxy`: a proxy on another machine or container, as an address or a range such as `172.16.0.0/12`. Repeat the flag or separate with commas. Without it only a proxy on this same machine is believed, and every other client's forged `X-Forwarded-For` is ignored. A warning is printed if it is given without `--behind-proxy`. |
| `--base-path` | `HW_BASE_PATH` | empty | Path prefix the proxy does not strip. |
| `--registration-token` | `HW_REGISTRATION_TOKEN` | made on first start | Adding a household needs this token (typed once in the app). Without the flag the server makes one, keeps it in `registration-token` in the data folder, and prints it at start (D-105). |
| `--open-registration` | `HW_OPEN_REGISTRATION` | off | Anyone who can reach the server may add a household. Only on a private network. A web page in a browser cannot add a household on such a server unless its address is in `--app-origin`; the desktop and phone apps are not affected. |
| `--app-origin` | `HW_APP_ORIGIN` | none | With `--open-registration`: the address your household web app is served from (for example `https://home.example:8443`), which may then add a household from the browser. Repeat or separate with commas. Servers with a token are not affected. |
| `--max-bodies` | `HW_MAX_BODIES` | 64 | Requests with a body (up to 4 MB each) handled at once. More are answered `503 busy` with `Retry-After: 5` at once; nothing queues. Requests with no body never need a slot. |
| `--max-uploads` | `HW_MAX_UPLOADS` | 8 | File uploads (up to 26 MB each) handled at once, in the same way. |
| `--max-households` | `HW_MAX_HOUSEHOLDS` | 20 | A cap on households. It does not limit storage on its own. |
| `--household-quota-mb` | `HW_HOUSEHOLD_QUOTA_MB` | 2048 | The most one household may store (changes and files). With the household cap, this bounds disk use. |
| `--link-quota-mb` | `HW_LINK_QUOTA_MB` | 256 | The most one household's report and job links may hold (Phase 12). Separate from the quota above. |
| `--no-recall-feed` | `HW_NO_RECALL_FEED` | off (the feed is on) | Do not download the US recall list for your households' devices; they then download it themselves (see below). |
| `--recall-every-minutes` | `HW_RECALL_EVERY_MINUTES` | 60 | How often to download new recalls (at least 5). |
| `--hosted` | `HW_HOSTED` | none | Run as Housewright hosting with this settings file (Phase 11; `deploy/hosted/hosted.example.toml`). **Leave it out for a self-hosted server**: without it the server behaves exactly as described on this page, no hosting routes exist and no accounts database is made. |

## The recall feed

The server downloads the public US product recall list from the Consumer
Product Safety Commission (`https://www.saferproducts.gov`, public domain)
and serves it to the devices of the households it holds, so phones with
recall checks switched on get new recalls within about an hour without
each downloading the list (D-154). It needs outgoing HTTPS to
`www.saferproducts.gov`; allow it in a firewall, or use
`--no-recall-feed`.

- The first download is about ten years of recalls, about 13 MB in
  yearly parts, 1.5 seconds apart; later downloads ask for the last few
  weeks each hour, with conditional requests where the CPSC supports
  them. After an error it waits twice as long each time, up to a day.
- It keeps the recalls in the server's database (tables `recalls` and
  `recall_state`, about 10 to 15 MB): public notices, nothing about any
  household.
- Devices ask `GET /v1/recalls?since=<cursor>`, signed by the device like
  every sync request; the request carries the cursor and nothing else, and
  devices match recalls against their things themselves. The server never
  learns what anyone owns (SECURITY.md).
- If the feed is off or has not been refreshed for three days, devices
  fall back to downloading from the CPSC directly, about once a day.
- Errors are logged as one line, without household details:
  `recall list download failed: …`.

## Tenant and contractor links (Phase 12)

The server also serves the small page that report links and job links open
(`/l/`, under the base path if there is one) and keeps what tenants and
contractors send, encrypted in their browser (D-180, SECURITY.md). Nothing
to switch on: a household device creates links through the same signed
requests as sync. For the links to work outside your home network:

- the server must be reachable from the internet at the address the
  household's devices use (the link is `https://<that address>/l/#…`), with
  a real HTTPS certificate (Caddy, above): Web Crypto runs only on secure
  pages, so a link over plain `http://` works only on `localhost`;
- keep `--behind-proxy` set when behind Caddy, so per-address limits see
  the real addresses (10 reports, then one a minute, per address; 10 a day
  and 300 in all per link). If the proxy is on another machine or container,
  also give its address with `--trusted-proxy`;
- the page sets its own strict Content Security Policy; a proxy that adds
  headers must not loosen it.

- serve the household web app from a different origin (another host name
  or port) than the server: the link page shares the server's origin, and
  the web app keeps the household's database and keys in the browser. This
  is now also enforced by the web app itself: its Sync setup, Move server, Join,
  Restore and Hosting sign-in refuse an address that is the app's own website
  ("That address is this app's own website. Use a different address for the
  sync server, so the two stay apart."). It does not stop a sync that was
  already set up that way, so if you did, move the server.

## The proxy setting

The server limits repeated attempts (pairing, recovery, creating a
household, link reports) per client address. Behind a proxy that address
comes from the proxy's `X-Forwarded-For` header, and the server believes
that header only when you have said there is a proxy (`--behind-proxy`) **and**
the connection comes from this same machine or from an address or range you
named with `--trusted-proxy`. Only the last address on the last header line is
used, and it must be a real address. If your proxy is on another machine or in
another container and you do not name it, the limits see only the proxy and are
shared by every phone. If you publish the port to your home network and also
set `--behind-proxy`, anyone there could choose the address the limits see.

## Serving the web app

If you also host the household web app, send these headers on every response
(a page's own policy cannot forbid being framed; these must come from the
host):

```
Content-Security-Policy: frame-ancestors 'none'
X-Frame-Options: DENY
Cross-Origin-Opener-Policy: same-origin
X-Content-Type-Options: nosniff
Referrer-Policy: no-referrer
```

Serve it on its own host name or port, never the sync server's. The app's own
page already carries the rest of its content policy. If you use
`--open-registration`, name the web app's address with `--app-origin`.

## What the server answers when it is busy or slow

`408` after a whole-request timeout; `503 busy` when no body slot is free
(devices try again at the next sync); `413 too_many_batches` for a push of more
than 64 batches (the app sends one); `401 clock_skew` and the other signature
answers now come before the body is read, from the headers alone. A client that
stops reading a file download keeps one connection and file handle open until
the operating system gives up, which `LimitNOFILE` bounds.

Links live in the tables `links`, `link_reports` and `link_replies`. They
have their own quota per household, `--link-quota-mb` (`HW_LINK_QUOTA_MB`,
default 256), apart from the sync quota, so links can never stop a
household's sync; household devices acknowledge each report they import,
and the server then drops its contents. A stopped or expired link and
everything sent to it is deleted 90 days later. Logs never show link ids
or tokens.

## Commands besides running the server (Phase 11)

| Command | What it does |
|---|---|
| `housewright-server snapshot --data-dir D --out DIR` | Consistent copies of the databases (safe while the server runs), for backups; back up `blobs/` beside them. |
| `housewright-server import-archive --data-dir D FILE` | Load a household's encrypted copy, downloaded from Housewright hosting, into this server (stop the server first). |
| `housewright-server page-release [--sign-key FILE]` | Print the tenant page's release record (file hashes and digest), signed with an offline key if given. |
| `housewright-server release-key --out FILE` | Make an offline key for signing tenant page releases. |

## Moving from Housewright hosting

1. On the hosted household's owner device: Settings, Sync, "Download
   everything", "The server's encrypted copy". It is a plain `.tar` of
   encrypted data only.
2. Set up your server as above, stop it, then
   `housewright-server import-archive --data-dir /var/lib/housewright housewright-encrypted-copy.tar`
   and start it again.
3. On each device: Settings, Sync and devices, "The household moved to
   another server", and type the new address. The device proves to the new
   server that it belongs to the household, then carries on syncing there;
   nothing on the devices changes. (Or restore a fresh device with the
   recovery key.) Cancel the hosting plan afterwards.

## Upgrading

On the first start after updating to a version with the 2026-11-29 fixes, the
server creates a table that keeps each household's storage total and counts
the existing data once, in one step. For a large server this takes a moment;
nothing else needs doing.

## Backups of the server

Back up the data folder (stop the server, or run `housewright-server snapshot`
for a consistent copy of the database while it runs, plus `blobs/`). A server backup is encrypted data
only: on its own it is useless to anyone without a device or a recovery
key, and it is not a substitute for the app's own full backup. Restoring an
old server backup can lose changes made after it (see SECURITY.md, known
weaknesses); prefer keeping the server's disk healthy.

## What the server logs

Its start-up line, warnings and storage errors (kind only). It never logs
request bodies, paths or household ids.
