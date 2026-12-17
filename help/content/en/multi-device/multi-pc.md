# Multi-PC Interconnection & Control

If you work across an office workstation, a home desktop, a MacBook, or a remote dev box, you don’t need to juggle remote-desktop windows. Run Conflua Desktop on each computer—keeping every repository and agent local—and switch across all of them from **any single desktop app**.

## 1. Copy the Address on the Target PC

On the computer you want to control remotely, open **Settings → Connection**:

- **LAN**: Pick a network adapter and port (default `9082`), then click **Copy Address**. Clear the adapter whenever you want to stop LAN listening.
- **GATE**: Desktop connects to the default public relay (`https://conflua.preflite.cn`) out of the box (or you can add a self-hosted Gate). Click **Copy Address** to copy the pairing link, or choose **Disable** in the menu to disconnect.

> Desktop apps display these cards by default. In headless server mode (`conflua serve`), set `CONFLUA_REMOTE_ACCESS__VISIBLE=true` in `.env` and restart.

## 2. Add & Switch from Your Controlling PC

Desktop gives you two convenient entry points:

- **Header Device Switcher**: Click **Add Device** and paste the address; once approved, Conflua **jumps straight** into that remote PC’s workspace.
- **Settings → Connection → Connections**: Best when adding several machines in a row—after approval, you **stay on Settings** while the list refreshes.

### What to Expect When Adding

- **Checked before saving**: If the target PC is offline, unreachable, or rejected, the dialog shows the error inline and **never** saves a broken entry. Cancelling pairing leaves you where you were without kicking you back to local.
- **One card per PC**: Adding both LAN and GATE addresses for the same computer automatically groups them under one device card with live online status.
- **Pair once, switch freely**: Once two PCs have paired over either LAN or GATE, adding the other channel authenticates automatically using stored device credentials—no second 6-digit code needed ([LAN, GATE & Device Security](./networking-security.md)).

### Cross-Device Project Shuttle

When multiple PCs have cloned the same Git repository (matched by normalized remote URL regardless of SSH vs. HTTPS):

- Once Conflua detects the same repository on **2 or more devices**, a compact shuttle button appears next to the **top-right search button in the chat panel** (hidden for single-device projects).
- Open it to view every device holding that project along with live status (multiple checkouts on the same PC show their trailing directory path). Picking a device switches straight to the **same project** on that PC and restores its last active channel—no need to switch devices first and hunt for the project again.

![Desktop bottom-left device switcher showing LAN and GATE channels grouped under one remote PC](../../illustrations/desktop-multipc-switcher-en.png)

![Controlling a remote PC workspace with the highlighted remote device pill and Back to local PC menu item](../../illustrations/desktop-multipc-remote-en.png)

## 3. Clear Boundaries While Controlling a Remote PC

- **Theme and language stay yours**: Remote sessions always keep the controlling PC’s theme and language preferences.
- **Per-PC workspace isolation**: Each PC keeps its own last Project, active channel, and message drafts.
- **Browse remote folders directly**: Adding or editing a Project lets you browse the remote PC’s own folders.
- **Settings always edits your local PC**: Opening **Settings** while controlling a remote PC still edits your local host without disconnecting the remote view. Use **Return** in the top app menu (or the device switcher) whenever you want to come back to your local PC.
- **Removing locally doesn’t revoke host access**: Deleting a remote PC from your switcher only clears local state; revoke access on the target PC under **Settings → Connection → Authorization**.
