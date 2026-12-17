# Mobile (Android App & PWA)

When you step away from your desk, use the **Android App** or a **mobile browser (PWA)** to check team progress, inspect live terminals, listen to replies aloud, or assign the next task.

## Native Android App (Recommended)

The Android app is built specifically for multi-PC workflows and mobile networks:

- **Opens straight into your device list**: Connection management and mobile settings live natively inside the app, so launching with no devices or offline PCs opens immediately with zero waiting.
- **Automatic LAN / GATE routing**: Once you add both LAN and GATE addresses for a PC, they combine into one device card. Tapping the card tries LAN first and falls back to GATE automatically—and active chat sessions never abruptly reload mid-conversation.
- **Pair once, switch seamlessly**: After a single 6-digit pairing on either channel, moving between office Wi-Fi (LAN) and mobile data (GATE) verifies your device automatically without asking for approval again.
- **Mobile-first touches**: Hardware/gesture Back closes modals, terminals, and drawers step by step; built-in system voice read-aloud; one-tap GitHub Releases APK updates.

![Android native app: local Connections Hub, Client Settings, and Mobile Workspace](../../illustrations/mobile-android-en.png)

### Adding a PC on Android

1. Copy the PC’s LAN URL or GATE pairing link from **Settings → Connection**.
2. In Android’s **Connections** screen, tap **Add Device** and paste the address:
   - Reachability is checked first; offline or unreachable targets stay in the dialog with an error and are never saved.
   - Already-authorized PCs open immediately; first-time devices display a 6-digit code and save automatically once approved on the host PC.
3. Inside any workspace, tap the top-right device icon to jump to another PC, and tap Back to return instantly without reloading.
4. Removing a PC on your phone clears only local state and **does not revoke authorization on the PC**—revoke access under the PC’s **Settings → Connection → Authorization**.

## Everyday Mobile Interactions

- **Compact top bar**: Switch projects, switch devices, or open settings from one row; switch between chat, members, and tasks via tabs (pinch-to-zoom works on the task DAG).
- **Cross-device project shuttle**: When the same Git repository (matched by normalized remote URL) exists on multiple PCs you have visited in the Android app—or paired under the same GATE origin in a mobile browser—a shuttle button appears to the **left of the top-bar device icon**. Tap it to open a bottom sheet and jump directly to the same project on another PC without hunting for it again.
- **Collapsible composer & tap-to-reply**: Collapse the composer when reading; tapping an agent’s message when no recipients are selected picks that sender and expands the composer automatically.
- **Browse PC folders & upload photos**: Browse the remote PC’s folders when creating Projects, and attach images straight from your phone gallery.

## Mobile Settings (Local to Your Phone)

Mobile hides the controlled PC’s system settings. Tapping the gear icon opens **Client Settings**:

- Adjust theme, language, Auto Read Aloud (system voice on Android, browser voice on Mobile Web), default pairing label, and About / app updates.
- These stay strictly on your phone across all PCs and never overwrite any host computer.

## Mobile Browser / PWA (including iOS)

Open a PC’s LAN URL or GATE link in iOS Safari or Android Chrome and choose **Add to Home Screen** / **Install app**:

- Automatically reconnects and catches up on missed messages when you unlock your phone or return to the app.
- **Difference from the Android app**: Because browser security keeps LAN and GATE origins separate, pure browsers cannot share device credentials across them—so each channel requires its own pairing approval. An active network connection and online host PC are required.
