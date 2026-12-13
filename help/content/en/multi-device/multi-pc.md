# Multi-PC Interconnection & Control

When your work spans an office workstation, a home desktop, a MacBook, and remote dev boxes, you do not need remote-desktop juggling. Run Conflua Desktop on each machine—keeping repositories, toolchains, and agent sessions local—and switch across all of them from **any single desktop app**.

## Preparing a Target Host PC

Open Conflua Desktop on the host machine you want to control and go to **Settings → Connection**:

- **LAN Direct**: Under **Local Network (LAN)**, pick a network adapter and port (default `9082`), then click **Copy Address** (`http://<LAN-IP>:<port>`). Clearing the adapter disables LAN listening.
- **Public Relay (GATE)**: Desktop enables the default public relay (`https://conflua.preflite.cn`) out of the box, and also supports adding or switching to self-hosted Gate servers. Click **Copy Address** to copy the HTTPS pairing URL (`?device=<id>`), or choose **Disable** in the gateway menu whenever you want to close the tunnel.

> Desktop apps display these Connection settings by default. In headless Web server mode (`conflua serve`), set `CONFLUA_REMOTE_ACCESS__VISIBLE=true` in `~/.conflua/.env` or the process environment and restart.

## Adding & Switching Remote PCs

Desktop provides two entry points with context-aware navigation:

1. **Header Device Switcher**: Click **Add Device** and paste the target PC’s LAN URL or GATE pairing link. Once authorized or paired, Conflua **navigates directly** into the remote device’s workspace.
2. **Settings → Connection → Connections**: Adding a device here **stays on Settings and refreshes the list** after authorization, making batch onboarding effortless.

### Preflight, Grouping & Silent Re-Auth

- **Probe first, save after authorization**: Before writing anything to disk, Conflua probes reachability. If the target is offline, missing, or rejected, the add dialog stays open with an inline error and never pollutes your device list. Devices are persisted only after authorization, silent re-authentication, or completed 6-digit pairing. Cancelling cleans up provisional state without kicking you back to the local host.
- **Grouped device cards with live reachability**: Adding both LAN and GATE addresses for the same PC automatically groups them under one device card by `serverDeviceId` with channel-type icons and shared live online probing.
- **Silent cross-channel re-authentication**: Once two PCs complete a single 6-digit pairing over either LAN or GATE, adding the other channel authenticates silently via device-key challenge-response without asking for manual approval again. See [LAN, GATE & Device Security](./networking-security.md).

> **[Screenshot Placeholder · FIG-09]**: Desktop peer switcher and remote-control workspace showing grouped LAN/GATE device cards, header remote-device indicator, remote host directory picker, and the Return-to-local app menu item.

## Experience & Boundaries While Controlling a Remote PC

While controlling a remote host from your desktop app:

- **Your local appearance and language stay intact**: Remote peer-control sessions always preserve the controlling machine’s light/dark theme and language preferences.
- **Per-device workspace isolation**: Last opened Project, active channel, drafts, and caches are isolated per device and restore automatically when switching back.
- **Remote host directory browsing**: Creating or editing a Project on the remote host opens an embedded directory picker that displays and returns the remote host’s native raw paths (including Windows paths).
- **Local Settings & quick Return**:
  - Opening **Settings** while controlling a remote PC still targets and saves **local host** settings (including device management and local agents) without disconnecting the active remote workspace.
  - The top app menu exposes **Return** (alongside **Help** and **About**) to jump straight back to your local host, or switch back anytime from the device switcher.
- **Removing a device does not revoke host grants**: Removing a remote PC or an inactive channel locally clears only local records and caches; revoke access on the target PC under **Settings → Connection → Authorization**.
