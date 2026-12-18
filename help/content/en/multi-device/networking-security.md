# LAN, GATE & Device Security

Every computer running Conflua keeps its own code, chat history, and agents locally. Any phone or second PC that wants to connect must be approved right on the target PC.

## Two Ways to Connect: LAN & GATE

| Method | Address Example | Best For | Good to Know |
| --- | --- | --- | --- |
| **LAN** | `http://<local-IP>:9082` | Fastest direct access on trusted office/home Wi-Fi | Plain HTTP—use only on trusted private networks (Android blocks public plain HTTP automatically) |
| **GATE** | `https://<gate-domain>/?device=<id>` (default `https://conflua.preflite.cn`) | Commuting, travel, or mobile data | Host PC connects outbound—no router port forwarding needed; Gate only relays traffic and never stores code, chats, or private keys |

### Per-Adapter LAN Listening & Isolation

- **Per-adapter toggle**: Under **Settings → Connection → LAN**, the desktop app lists currently available LAN adapters (physical adapters are shown first by default, while disabled virtual adapters can be expanded on demand). Enabled adapters share a single listening port (default `9082`) and can be enabled or disabled individually.
- **Per-adapter network isolation**: The backend binds and listens **only** on explicitly enabled adapter IPs, leaving disabled adapters closed instead of exposing every interface via `0.0.0.0`. Multiple adapters can be enabled at the same time (such as Wi-Fi plus Ethernet or a virtual mesh adapter); disabling all adapters stops LAN listening completely.
- **Persistence & DHCP refresh**: Enabled states persist by adapter name. If DHCP changes an adapter’s IP address, click **Refresh adapters** to automatically re-bind and listen on the new IP.

### Concurrent Multi-Gateway Access & Credential Scope

- **Per-gateway toggles & fault isolation**: Under **Settings → Connection → Gateways**, you can enable multiple public or self-hosted Gates concurrently (newly added gateways start disabled). Each gateway runs its own outbound tunnel, status badge, and row-level error feedback—toggling, refreshing, or losing one gateway never disrupts other online gateways, and pairing decisions route strictly back to the originating gateway.
- **Shared host identity & trust boundary**: All gateways connected from the same host PC reuse that PC’s unified device ID and device secret in `~/.conflua/device.json`, keeping cross-gateway host recognition consistent. Only add trusted official or self-hosted Gate servers.

## 6-Digit Pairing & Seamless Switching

![Adding Devices, Pairing & Seamless Switching](../../illustrations/conflua-pairing-flow-en.png)

1. **Request pairing**: Paste the host PC’s LAN or GATE address on another PC, Android app, or mobile browser—or in Android **Connections / Add Device**, tap **Scan QR** (requests camera permission on demand, with manual entry fallback if denied or unavailable) to scan a hover-revealed QR code on the desktop app:
   - **Connection addresses dialog**: Click the link icon beside the local PC in the bottom-left device menu to open the flat **Connection addresses** list. Every enabled LAN address and every enabled GATE gateway address includes a hover QR code icon (popping up a fixed-size QR code) and a one-click copy button on the right.
   - **Settings → Connection**: Hover over the QR code icon (or click it on a gateway row for a scannable dialog) or click the one-click copy button on the right of any actively listening adapter row in **LAN** or any enabled gateway row in **Gateways**. To copy another saved remote PC’s address, open its `...` menu in **Connections** and choose **Copy address**.
   - Once confirmed online, click **Request Pairing** to show a 6-digit code.
   - **QR code security boundary**: QR codes are generated offline locally and **contain only the standard LAN or GATE connection URL**—they **never** carry long-lived credentials, private keys, or auto-approval tokens. Android validates scanned payloads with the same URL security policy as manual entry, and first-time connections still require confirming the 6-digit code on the host PC.
2. **Approve on the host PC**:
   - A banner appears at the top of the host PC (closing the banner only hides it locally and does not cancel the request).
   - Open **Settings → Connection → Authorization** on the host PC, check the **6-digit code**, **method (`LAN` / `GATE`)**, and **device name**, then click **Approve**.
3. **3-minute timeout**: Requests expire automatically after **3 minutes**; just request a fresh code on the client if it timed out.
4. **Switch channels without re-pairing**: Desktop and Android each save their own private device credentials locally (never leaving the device, surviving upgrades and reinstalls). Pair once over LAN or GATE, and switching to the other channel authenticates automatically with no second approval.
   - **Pure browser / PWA exception**: Browser security prevents sharing credentials across LAN and GATE origins, so pure browsers pair each channel separately.

![Desktop Settings → Connection showing LAN adapter, GATE gateway, Connections, and Authorization](../../illustrations/desktop-settings-connection-en.png)

## Managing & Revoking Access

Under **Settings → Connection → Authorization** on the host PC:

- Each trusted client appears as one card showing a PC/phone icon, authorized channels (`LAN` / `GATE`), and timestamp (hover for exact time); previously revoked devices stay tucked under a collapsible **Revoked** section.
- Clicking **Revoke** immediately invalidates both LAN and GATE access for that device and disconnects active sessions. Revoked clients never automatically re-request pairing—you must initiate pairing manually again.
