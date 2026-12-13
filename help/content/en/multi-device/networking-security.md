# LAN, GATE & Device Security

Conflua’s multi-PC and mobile connectivity combines **device-level cryptographic trust** with **dual-mode transport**: repositories, sessions, and chat history stay on the host PC, and every external client requires explicit approval on the host.

## Dual-Mode Transports: LAN & GATE

A host PC can enable either or both transports simultaneously:

| Transport | URL Form | Best For | Key Constraints |
| --- | --- | --- | --- |
| **LAN Direct** | `http://<private-IP>:<port>` (default `9082`) | High-speed direct access on trusted office/home Wi-Fi | Plaintext HTTP—use only on trusted private networks. The Android shell strictly restricts HTTP to RFC 1918 IPv4 (`10/8`, `172.16/12`, `192.168/16`), private/link-local IPv6, loopback, and `.local` hosts, rejecting public plaintext HTTP |
| **GATE Relay** | `https://<gate-domain>/?device=<id>` (default `https://conflua.preflite.cn`) | Commuting, travel, and cross-network remote access | Host PC dials an outbound `wss://` tunnel—no open inbound ports or router port forwarding required. Gate relays traffic and issues `HttpOnly` cookies without storing workspace data or private keys |

## 6-Digit Pairing & Approval Flow

1. **Client initiates pairing**: Paste a host PC’s LAN or GATE URL on another PC, Android app, or browser. If the target is online and not yet authorized, confirm your client label and click **Request Pairing** to display a 6-digit confirmation code.
2. **Host PC approves**:
   - A top alert banner announces the requesting device with a **View Request** button (the banner omits the code itself; dismissing it only hides the banner locally and does not cancel or reject the request).
   - Open **Settings → Connection → Authorization** on the host PC, verify the **6-digit code**, **transport (`LAN` / `GATE`)**, and **device name**, then click **Approve** or **Reject**.
3. **Expiration & abuse guards**:
   - Pairing requests expire strictly after **3 minutes (180 seconds)** and are pruned automatically—re-initiate from the client if expired.
   - Revoked pairings never automatically resend requests; the user must initiate a fresh pairing manually.
   - Approvals and revocations commit atomically in SQLite (`remote_access.db`), while Go Gate enforces a global active-pairing cap and separate rate-limit buckets for challenge and exchange calls.

> **[Screenshot Placeholder · FIG-11]**: PC **Settings → Connection** showing the LAN card, GATE card with copyable addresses, and Authorization cards grouped by device icon with pending, authorized, and collapsible Revoked sections.

## Standalone Device Identity & Silent Cross-Channel Auth

Conflua anchors trust to a **device identity** rather than a single network URL:

- **PC Device Profile (`~/.conflua/device.json`)**: Each PC stores its `deviceId`, `deviceSecret`, and ECDSA P-256 keypair in `~/.conflua/device.json` (`0600` on POSIX), decoupled from `preferences.json`. Upgrading, reinstalling, or resetting preferences preserves device identity so paired PCs and phones stay authorized.
- **Android Keystore Identity**: The Android shell persists an origin-independent ECDSA P-256 signing key inside Android Keystore.
- **Silent LAN ↔ GATE Re-Authentication**: After a PC or Android client completes one 6-digit pairing over **either** LAN or GATE, switching to the other channel on the same host triggers automatic challenge-response verification. Once the host verifies the client’s signature, it issues an isolated session credential for the new channel with **no second manual approval**:
  - Private keys never leave the client device;
  - LAN and GATE session credentials remain strictly isolated;
  - Pure browsers / PWAs cannot share keys across `http://<LAN>` and `https://<GATE>` due to browser origin rules, so each channel pairs separately.

## Authorization Management & Unified Revocation

Under **Settings → Connection → Authorization** on the host PC:

- **Per-device entity cards**: Each trusted client is shown as a single card with a device-type icon (PC / phone), authorized transport badges (`LAN` / `GATE`), and compact timestamps (hover for full timestamps).
- **Collapsible Revoked section**: Previously revoked devices stay tucked away to keep active grants scannable.
- **One-click multi-channel revocation**: Clicking **Revoke** immediately invalidates that device’s grants across **all channels (LAN and GATE)** and terminates active connections.
