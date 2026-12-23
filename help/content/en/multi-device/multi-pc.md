# Multi-PC Interconnection & Control

If you work across an office workstation, a home desktop, a MacBook, or a remote dev box, you don’t need to juggle remote-desktop windows. Run Conflua Desktop on each computer—keeping every repository and agent local—and switch across all of them from **any single desktop app**.

## 1. Copy the Address on the Target PC

On the computer you want to control remotely, open **Settings → Connection** (or click the link icon beside the local PC in the bottom-left device menu to open the **Connection addresses** dialog):

- **LAN**: Toggle individual network adapters on (physical adapters appear first and disabled virtual adapters can be expanded on demand; all enabled adapters share one port defaulting to `9082`). Each actively listening row provides a hover QR code icon and a one-click copy button on the right. Turn all adapters off to stop LAN listening.
- **GATE**: Desktop connects to the default public relay (`https://conflua.preflite.cn`) out of the box (and lets you add self-hosted Gates). Each gateway has its own toggle so you can keep **multiple gateways enabled concurrently** with isolated status and error reporting. Every enabled row provides an inline QR code button (hover preview or click for a scannable dialog) and a one-click copy button, toggle off to disconnect, and use the `...` menu for refresh, rename, and delete. The bottom-left **Connection addresses** dialog lists all enabled gateways as well.

> Desktop apps display these cards by default. In headless server mode (`make webapi` or `python -m conflua.server`), set `CONFLUA_REMOTE_ACCESS__VISIBLE=true` in `.env` and restart.

## 2. Add & Switch from Your Controlling PC

Desktop gives you two convenient entry points:

- **Bottom-Left Device Switcher**: Click **Add Device** and paste the address; once approved, Conflua **jumps straight** into that remote PC’s workspace.
- **Settings → Connection → Connections**: Best when adding several machines in a row—after approval, you **stay on Settings** while the list refreshes. Each connection row’s `...` menu offers **Copy address**, refresh, rename, and remove.

### What to Expect When Adding

- **Checked before saving**: If the target PC is offline, unreachable, or rejected, the dialog shows the error inline and **never** saves a broken entry. Cancelling pairing leaves you where you were without kicking you back to local.
- **Flat, low-noise connection list**: Each LAN or GATE connection appears as a flat item in **Connections** and the bottom-left device menu with a right-side channel badge (`LAN` / `GATE`). Status indicators appear only for checking, offline, unauthorized, or device-changed states rather than cluttering normal online rows.
- **Pair once, switch freely**: Once two PCs have paired over either LAN or GATE, adding the other channel authenticates automatically using stored device credentials—no second 6-digit code needed ([LAN, GATE & Device Security](./networking-security.md)).

### Cross-Device Project Shuttle

When multiple PCs have cloned the same Git repository (matched by normalized remote URL regardless of SSH vs. HTTPS):

- Once Conflua detects the same repository on **2 or more devices**, a compact shuttle button appears next to the **top-right search button in the chat panel** (hidden for single-device projects).
- Open it to see a flat list of every device holding that project (multiple checkouts on the same PC display their trailing directory path, and only abnormal/offline states show status hints). Picking a device switches straight to the **same project** on that PC and restores its last active channel—no need to switch devices first and hunt for the project again.

![Top-right Cross-Device Project Shuttle menu listing every device holding the same Git repository](../../illustrations/desktop-device-shuttle-en.png)

![Desktop bottom-left device switcher listing local and remote PC connections in a flat menu](../../illustrations/desktop-multipc-switcher-en.png)

![Controlling a remote PC workspace with the highlighted remote device pill and Back to local PC menu item](../../illustrations/desktop-multipc-remote-en.png)

## 3. Clear Boundaries While Controlling a Remote PC

- **Theme and language stay yours**: Remote sessions always keep the controlling PC’s theme and language preferences.
- **Per-PC workspace isolation**: Each PC keeps its own last Project, active channel, and message drafts.
- **Browse remote folders directly**: Adding or editing a Project lets you browse the remote PC’s own folders.
- **Settings always edits your local PC**: Opening **Settings** while controlling a remote PC still edits your local host without disconnecting the remote view. Use **Return** in the top app menu (or the device switcher) whenever you want to come back to your local PC.
- **Removing locally doesn’t revoke host access**: Deleting a remote PC from your switcher only clears local state; revoke access on the target PC under **Settings → Connection → Authorization**.
