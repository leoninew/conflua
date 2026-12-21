# Mobile (Android App & PWA)

When you step away from your desk, use the **Android App** or a **mobile browser (PWA)** to check team progress, inspect live activity, listen to replies aloud, or assign the next task.

## Native Android App (Recommended)

The Android app is built specifically for multi-PC workflows and mobile networks:

- **Opens straight into your device list**: Connection management and mobile settings live natively inside the app, so launching with no devices or offline PCs opens immediately with zero waiting.
- **Flat LAN / GATE connection list**: Each LAN or GATE address you add appears as its own flat device card with a left-side channel icon (`LAN` / `GATE`), a compact address subtitle, and a `...` menu with **Copy address**, refresh, rename, and remove. Status hints appear only while checking, connecting, or offline, and active chat sessions never abruptly reload mid-conversation.
- **Pair once, switch seamlessly**: After a single 6-digit pairing on either channel, moving between office Wi-Fi (LAN) and mobile data (GATE) verifies your device automatically without asking for approval again.
- **Mobile-first touches**: Hardware/gesture Back closes modals, activity views, and drawers step by step; built-in system voice read-aloud; one-tap GitHub Releases APK updates.
- **Native background notifications & optional keep-alive (no cloud push)**: When alerts are enabled, new matching replies arriving while the app is in the background appear in the Android notification shade—tapping a notification opens that host PC’s channel and message directly (Android 13+ requests runtime notification permission on demand, and declining never blocks other features). Android settings also offer an opt-in **Keep connection in background** toggle (off by default): turning it on runs a low-priority ongoing notification that you can stop anytime from Settings or the notification’s **Stop** action. No third-party cloud push is ever used, keeping your self-hosted setup private.

![Android native app: local Connections Hub, Client Settings, and Mobile Workspace](../../illustrations/mobile-android-en.png)

### Adding a PC on Android

1. Get the host PC’s connection address or QR code:
   - In the desktop app’s bottom-left device menu, click the link icon on the right side of the local PC row to open the compact **Connection addresses** dialog. It lists each enabled **LAN** address alongside the **GATE** address—each row provides a hover QR code icon (popping up a fixed-size QR code for scanning) and a one-click copy button on the right.
   - You can also use **Settings → Connection**: hover over the QR code icon (or click the one-click copy button) on the right of each actively listening adapter row in **LAN** or the active gateway row in **GATE**. To copy another saved remote PC’s address, open its `...` menu in **Connections** and choose **Copy address**.
2. In Android’s **Connections** screen or **Add Device** dialog:
   - **Scan QR**: Tap **Scan QR** and grant camera permission on demand to scan the QR code and connect directly; if camera permission is denied or no camera is available, you can fall back to pasting the address manually.
   - **Paste manually**: Paste the PC’s LAN URL or GATE pairing link in **Add Device** and confirm.
   - Reachability is checked first; offline or unreachable targets stay in the dialog with an error and are never saved.
   - QR codes are generated offline locally and encode only the standard LAN or GATE connection URL—never long-lived credentials, private keys, or auto-approval tokens: already-authorized PCs open immediately, while first-time devices still require confirming the 6-digit code on the host PC and save automatically once approved.
3. Inside any workspace, tap the top-right device icon to jump to another PC, and tap Back to return instantly without reloading.
4. Removing a PC on your phone clears only local state and **does not revoke authorization on the PC**—revoke access under the PC’s **Settings → Connection → Authorization**.

## Everyday Mobile Interactions

- **Compact top bar & project sorting**: Switch projects, switch devices, or open settings from one row; the mobile project picker supports sorting by **Default**, **A–Z / Z–A**, **Created (oldest / newest first)**, and **Unread first** (saved locally without altering custom order); switch between chat, members, and tasks via tabs (pinch-to-zoom works on the task DAG).
- **Cross-device project shuttle**: When the same Git repository (matched by normalized remote URL) exists on multiple PCs you have visited in the Android app—or paired under the same GATE origin in a mobile browser—a **Project devices** shuttle button appears to the **left of the top-bar device icon**. Tap it to open a bottom sheet listing every matching device (with trailing directory paths shown when one PC holds multiple checkouts) and jump directly to the same project on another PC without hunting for it again.
- **Collapsible composer & tap-to-reply**: Collapse the composer when reading; tapping an agent’s message when no recipients are selected picks that sender and expands the composer automatically.
- **Browse PC folders & upload photos**: Browse the remote PC’s folders when creating Projects, and attach images straight from your phone gallery.
- **Pull-to-refresh**: Pull down at the top of the mobile Chat timeline, Channels list, or Tasks panel and release to refresh the active view.
- **Receive system shares (draft only, never auto-sent)**: Share text or images from any Android app into Conflua to populate the active writable channel’s composer draft (if you are viewing an archived channel or haven’t entered a workspace yet, Conflua holds the share safely and prompts you to switch to an active channel). Shared content is **never sent automatically**—review recipients and tap Send manually.
- **Save to Gallery, share images & Android voice input**: In the Image Lightbox, Android adds **Save to gallery** (`Pictures/Conflua`) and system **Share** (while Web and Desktop offer direct **Download**). On Android devices with system speech recognition, the composer toolbar shows a microphone button to insert dictated text at the cursor (automatically hidden on unsupported devices).

## Mobile Settings (Local to Your Phone)

Mobile hides the controlled PC’s system settings. Tapping the gear icon opens **Client Settings**:

- Adjust theme, language, Auto Read Aloud (system voice on Android, browser voice on Mobile Web), Message Alerts (notification permission and scope), Android’s **Keep connection in background** toggle (off by default, stoppable anytime from Settings or the notification shade), default pairing label, and About / app updates.
- These stay strictly on your phone across all PCs and never overwrite any host computer.

## Mobile Browser / PWA (including iOS)

Open a PC’s LAN URL or GATE link in iOS Safari or Android Chrome and choose **Add to Home Screen** / **Install app**:

- Automatically reconnects and catches up on missed messages when you unlock your phone or return to the app.
- **Difference from the Android app**: Because browser security keeps LAN and GATE origins separate, pure browsers cannot share device credentials across them—so each channel requires its own pairing approval. An active network connection and online host PC are required.
