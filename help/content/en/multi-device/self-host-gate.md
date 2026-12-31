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
  --instances-file ./gate-instances.json
```

### Option B: Direct TLS Certificates

```bash
./build/gate serve \
  --listen :8443 \
  --public-origin https://conflua.example.com \
  --tls-cert /path/to/fullchain.pem \
  --tls-key /path/to/privkey.pem \
  --static-dir ./web/dist \
  --instances-file ./gate-instances.json
```

> For local development testing only, pass `--allow-insecure-http` to permit plain HTTP.

## 3. Control Which PCs Can Connect

- **Auto-register on first connect (default `--auto-register=true`)**: Your PCs register automatically into `--instances-file` on first connection—ideal for personal use.
- **Pre-registered PCs only**: Pass `--auto-register=false` and manage allowed hosts explicitly:

```bash
./build/gate instance add    ...
./build/gate instance list   --instances-file ./gate-instances.json
./build/gate instance rotate ...
./build/gate instance revoke ...
```

## 4. Containers & Switching Desktop to Your Gate

- `gate/Dockerfile` and `gate/Dockerfile.cn` build a ready-to-run container image bundling the Web UI.
- Once running, open **Settings → Connection → Gateways** on your host PC, add and enable `https://conflua.example.com`, and copy the new pairing link for your other PCs or phone.
