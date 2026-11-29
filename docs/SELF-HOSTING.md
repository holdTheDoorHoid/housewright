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

```sh
docker build -f crates/server/deploy/Dockerfile -t housewright-server .
docker run -d --name housewright -p 127.0.0.1:8787:8787 -v hw-data:/data housewright-server
```

and put Caddy in front as above.

## 5. Or as a Home Assistant add-on

D-26 item 4. `integrations/home-assistant/addon/housewright/` packages the
server and the Home Assistant bridge in one add-on, with everything in the
add-on's `/data` (so Home Assistant's backups include it):

| Option | Default | Meaning |
|---|---|---|
| `server` | on | Run `housewright-server` on port 8787 (data in `/data/server`). |
| `bridge` | on | Run `housewright-bridge` for the Housewright integration (data in `/data/bridge`). Its API (port 8788) is only on the add-on network; the log prints the address and token to enter in Home Assistant. |
| `open_registration` | off | As `--open-registration`. Off: the registration token is printed in the log and kept in `/data/server/registration-token` (D-105). |
| `household_quota_mb` | 2048 | As `--household-quota-mb`. |
| `ssl`, `certfile`, `keyfile` | off, `fullchain.pem`, `privkey.pem` | Serve HTTPS with a certificate from Home Assistant's `/ssl` folder. Without it the server runs as `--behind-proxy`: phones need HTTPS (D-96), so put a proxy with a certificate in front (for example the NGINX Proxy Manager add-on) and use that address in the app. |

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
| `--behind-proxy` | `HW_BEHIND_PROXY` | off | Plain HTTP for a local proxy; trusts its `X-Forwarded-For` for rate limits. |
| `--base-path` | `HW_BASE_PATH` | empty | Path prefix the proxy does not strip. |
| `--registration-token` | `HW_REGISTRATION_TOKEN` | made on first start | Adding a household needs this token (typed once in the app). Without the flag the server makes one, keeps it in `registration-token` in the data folder, and prints it at start (D-105). |
| `--open-registration` | `HW_OPEN_REGISTRATION` | off | Anyone who can reach the server may add a household. Only on a private network. |
| `--max-households` | `HW_MAX_HOUSEHOLDS` | 20 | A cap on households. It does not limit storage on its own. |
| `--household-quota-mb` | `HW_HOUSEHOLD_QUOTA_MB` | 2048 | The most one household may store (changes and files). With the household cap, this bounds disk use. |
| `--link-quota-mb` | `HW_LINK_QUOTA_MB` | 256 | The most one household's report and job links may hold (Phase 12). Separate from the quota above. |
| `--no-recall-feed` | `HW_NO_RECALL_FEED` | off (the feed is on) | Do not download the US recall list for your households' devices; they then download it themselves (see below). |
| `--recall-every-minutes` | `HW_RECALL_EVERY_MINUTES` | 60 | How often to download new recalls (at least 5). |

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
  and 300 in all per link);
- the page sets its own strict Content Security Policy; a proxy that adds
  headers must not loosen it.

- serve the household web app from a different origin (another host name
  or port) than the server: the link page shares the server's origin, and
  the web app keeps the household's database and keys in the browser.

Links live in the tables `links`, `link_reports` and `link_replies`. They
have their own quota per household, `--link-quota-mb` (`HW_LINK_QUOTA_MB`,
default 256), apart from the sync quota, so links can never stop a
household's sync; household devices acknowledge each report they import,
and the server then drops its contents. A stopped or expired link and
everything sent to it is deleted 90 days later. Logs never show link ids
or tokens.

## Backups of the server

Back up the data folder (stop the server, or copy `housewright-server.db`
with `sqlite3 .backup`, plus `blobs/`). A server backup is encrypted data
only: on its own it is useless to anyone without a device or a recovery
key, and it is not a substitute for the app's own full backup. Restoring an
old server backup can lose changes made after it (see SECURITY.md, known
weaknesses); prefer keeping the server's disk healthy.

## What the server logs

Its start-up line, warnings and storage errors (kind only). It never logs
request bodies, paths or household ids.
