# Self-Hosting Go Gate

Conflua ships with the default public relay `https://conflua.preflite.cn` for immediate remote access. If you prefer all tunnel traffic to pass exclusively through your own server or private DMZ, deploy the standalone Go Gate included in the repository (`gate/`).

## Role & Security Model

- **Stateless traffic relay**: Gate holds outbound WebSocket tunnels from host PCs, forwards HTTP/WS requests, relays cross-channel challenge-response exchanges, and issues `HttpOnly` grant cookies.
- **Zero business-data persistence**: Code repositories, chat timelines, task databases, and device private keys never reside on Gate.
- **Built-in hardening**: Enforces a global active-pairing cap, separate rate-limit buckets for challenge/exchange endpoints, and UTF-8 rune-safe truncation for multi-byte device names.

## 1. Build Web Assets & Gate Binary

Requires **Node.js + pnpm** (for `web/dist`) and **Go 1.24+** (for `gate/`):

```bash
cd web && corepack pnpm install --frozen-lockfile && corepack pnpm build
cd .. && make gate-build
```

This writes `build/gate` (`build/gate.exe` on Windows). Run unit tests, race checks, and `go vet` with:

```bash
make gate-test
```

## 2. Run Gate

Serve Gate over HTTPS using either a reverse proxy or direct TLS certificates:

### Option A: Behind Nginx / Caddy Reverse Proxy (Recommended)

Let your reverse proxy terminate TLS and forward WebSocket upgrades, passing `--trusted-proxy` so Gate honors forwarded `HTTPS` / `WSS` headers:

```bash
./build/gate serve \
  --listen 127.0.0.1:8443 \
  --public-origin https://conflua.example.com \
  --trusted-proxy \
  --static-dir ./web/dist \
  --instances-file ./gate-instances.json
```

### Option B: Direct TLS Certificates

Provide certificates via `--tls-cert` and `--tls-key` (or `CONFLUA_GATE_TLS_CERT` / `CONFLUA_GATE_TLS_KEY`):

```bash
./build/gate serve \
  --listen :8443 \
  --public-origin https://conflua.example.com \
  --tls-cert /path/to/fullchain.pem \
  --tls-key /path/to/privkey.pem \
  --static-dir ./web/dist \
  --instances-file ./gate-instances.json
```

> Only for local development testing, pass `--allow-insecure-http` (or `CONFLUA_GATE_ALLOW_HTTP=true`). Always use HTTPS in production.

## 3. Instance Registration Policy

- **Trust-On-First-Use (TOFU, default `--auto-register=true`)**: Host PCs register automatically on their first connection and persist into `--instances-file`.
- **Explicit Pre-Registration**: Pass `--auto-register=false` to restrict access strictly to pre-registered hosts, and manage them with:

```bash
./build/gate instance add    ...
./build/gate instance list   --instances-file ./gate-instances.json
./build/gate instance rotate ...
./build/gate instance revoke ...
```

## 4. Container Images & Connecting Host PCs

- `gate/Dockerfile` and `gate/Dockerfile.cn` build both Web assets and the Go Gate binary into a container image.
- On each host PC, open **Settings → Connection → Gateways**, add and enable `https://conflua.example.com`, and copy its pairing link for other PCs or phones.
- If a host PC has a broken proxy environment variable set, the desktop outbound tunnel automatically falls back to a direct connection.
