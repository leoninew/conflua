# LAN, GATE & Device Security

Every computer running Conflua keeps its own code, chat history, and agents locally. Any phone or second PC that wants to connect must be approved right on the target PC.

## Two Ways to Connect: LAN & GATE

| Method | Address Example | Best For | Good to Know |
| --- | --- | --- | --- |
| **LAN** | `http://<local-IP>:9082` | Fastest direct access on trusted office/home Wi-Fi | Plain HTTP—use only on trusted private networks (Android blocks public plain HTTP automatically) |
| **GATE** | `https://<gate-domain>/?device=<id>` (default `https://conflua.preflite.cn`) | Commuting, travel, or mobile data | Host PC connects outbound—no router port forwarding needed; Gate only relays traffic and never stores code, chats, or private keys |

## 6-Digit Pairing & Seamless Switching

![Adding Devices, Pairing & Seamless Switching](../../illustrations/conflua-pairing-flow-en.png)

1. **Request pairing**: Paste the host PC’s LAN or GATE address on another PC, Android app, or mobile browser—or in Android **Connections / Add Device**, tap **Scan QR** (requests camera permission on demand, with manual entry fallback if denied or unavailable) to scan the LAN / GATE QR code shown in the host PC’s **Local connection addresses** dialog. Once confirmed online, click **Request Pairing** to show a 6-digit code.
   - **QR code security boundary**: QR codes are generated offline on the host PC and **encode only the standard connection URL** (LAN or GATE)—they **never** carry long-lived credentials, private keys, or auto-approval tokens. Android validates scanned payloads with the same URL security policy as manual entry, and first-time devices still require manual approval on the host PC.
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
