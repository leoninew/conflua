# Self-Hosting Gate

Conflua comes with the default public relay `https://conflua.preflite.cn` out of the box. If you want all remote traffic to pass only through your own server, deploy the Rust Gate binary included in the repository (`crates/conflua-gate/`).

Gate only forwards connections—it never stores your repositories, chat history, task databases, or device private keys.

## 1. Build Web Assets & Gate Binary

Requires **Node.js + pnpm** and **Rust 1.90+**:

```bash
cd web && corepack pnpm install --frozen-lockfile && corepack pnpm build
cd .. && make gate-build
```

The binary outputs to `build/gate` (`build/gate.exe` on Windows). Run `make gate-test` to verify tests.

## 2. Run Gate

Always use HTTPS in production—pick either setup below:

### Option A: Behind Nginx / Caddy Reverse Proxy (Recommended)

Pass `--trusted-proxy` so Gate recognizes forwarded HTTPS / WSS headers from your proxy:

```bash
./build/gate serve \
  --listen 127.0.0.1:8443 \
  --public-origin https://conflua.example.com \
  --trusted-proxy \
  --static-dir ./web/dist \
  --db-file ./gate.db
```

### Option B: Direct TLS Certificates

```bash
./build/gate serve \
  --listen :8443 \
  --public-origin https://conflua.example.com \
  --tls-cert /path/to/fullchain.pem \
  --tls-key /path/to/privkey.pem \
  --static-dir ./web/dist \
  --db-file ./gate.db
```

> For local development testing only, pass `--allow-insecure-http` to permit plain HTTP.

## 3. Control Which PCs Can Connect

- **Auto-register on first connect (default `--auto-register=true`)**: Your PCs register automatically into the SQLite WAL database (`--db-file`, default `./gate.db`)—ideal for personal use.
- **Seamless upgrade from legacy `instances.json`**: If upgrading from `--instances-file ./gate-instances.json`, keep passing `--instances-file` (or both `--db-file ./gate.db --instances-file ./gate-instances.json`) and Gate will idempotently import existing records into SQLite on first startup while leaving the original JSON untouched.
- **Pre-registered PCs only**: Pass `--auto-register=false` and manage allowed hosts explicitly:

```bash
./build/gate device add    ...
./build/gate device list   --db-file ./gate.db
./build/gate device rotate ...
./build/gate device revoke ...
```

## 4. Read-Only Overview Page (Optional)

To view connected device online status, Conflua version breakdown, and platform/architecture distribution in a browser without SSHing into the server, configure both a **custom hidden path** and an **administrator token** (disabled by default when unset):

```bash
export CONFLUA_GATE_ADMIN_PATH="/_ops/your-secret-path"
export CONFLUA_GATE_ADMIN_TOKEN="replace-with-a-random-secret-at-least-16-chars"
```

- Both `CONFLUA_GATE_ADMIN_PATH` (leading `/`, length 4–128, cannot collide with reserved prefixes like `/api`, `/gate`, `/tunnel`, `/portal`, `/docs`) and `CONFLUA_GATE_ADMIN_TOKEN` (at least 16 characters) must be set together; partial or invalid configuration fails fast on startup.
- The page is strictly read-only, never linked from the portal/docs/sitemap, sends `noindex, nofollow` and `no-store`, and authenticates via `HttpOnly; SameSite=Strict` session cookies (or `Authorization: Bearer <token>` against `<path>/api/overview`).
- Older clients that do not report metadata are grouped under `unknown` so legacy deployments are easy to spot.

## 5. Containers & Switching Desktop to Your Gate

- `gate/Dockerfile` and `gate/Dockerfile.cn` build a ready-to-run container image bundling the Web UI.
- Once running, open **Settings → Connection → Gateways** on your host PC, add and enable `https://conflua.example.com`, and copy the new pairing link for your other PCs or phone.
