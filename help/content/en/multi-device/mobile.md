# Mobile (Android App & PWA)

Conflua supports mobile access via a **native Android app** and an installable **standalone PWA**, letting you monitor Agent Teams, approve decisions, inspect terminals, listen to replies, and dispatch new tasks from anywhere.

## Native Android App (Recommended)

The Capacitor-based Android shell is built specifically for multi-PC workflows and unreliable networks:

- **Zero-latency local Connection Hub**: Connection management and client settings live natively inside the app. Zero-device or offline launches open in `0ms` without waiting on a remote server.
- **Unified dark splash & smooth transitions**: Cold launch displays a dark branded splash across light and dark modes, while a transition curtain eliminates white flashes during device switches and reloads.
- **Grouped multi-channel routing**: LAN and GATE endpoints for the same PC group under one device card. On startup or tap, Conflua probes endpoints in parallel (LAN 2.5s / GATE 4.0s) and selects `LAN (authorized) > GATE (authorized) > LAN (online) > GATE (online)` automatically. Active chat sessions never abruptly switch origin mid-conversation.
- **Android Keystore identity & silent re-auth**: Stores an origin-independent ECDSA P-256 signing key in Android Keystore. Once you add both LAN and GATE endpoints for a host PC and pair once with a 6-digit code over either channel, subsequent switches between Wi-Fi LAN and mobile-data GATE re-authenticate silently.
- **Native mobile integration**:
  - **Layered Back button**: Dismisses lightbox/modals → terminal drawer → project sheet/search → side drawers in order before exiting;
  - **Native TTS read-aloud**: Uses Android `TextToSpeech` for incoming agent replies;
  - **In-app APK updates**: Fetches latest signed APK from GitHub Releases, verifies SHA-256, package ID, and `versionCode`, and hands off to the system installer;
  - **Debug & Release coexistence**: Debug builds use `cn.preflite.conflua.debug`, launcher label `Conflua Debug`, and pairing suffix `(Debug)` so they coexist safely with signed release installs.

> **[Screenshot Placeholder · FIG-10]**: Android app views showing the local Hub grouped device list, local Client Settings, mobile workspace channel/member tabs, and collapsible composer.

### Connecting a PC from Android

1. Copy the host PC’s LAN address (`http://<private-IP>:9082`) or GATE pairing link (`https://.../?device=<id>`) from **Settings → Connection**.
2. In Android’s local **Connections** Hub, tap **Add Device** and paste the address:
   - Reachability is probed in memory first; offline or unreachable targets stay in the dialog with inline errors and are never persisted.
   - Authorized or silently re-authenticated targets open immediately and save; unpaired targets open the 6-digit pairing view and save once approved.
3. Inside any workspace, tap the fixed device icon in the top-right header to open the local **Connections** overlay and return instantly without reloading. Removing a saved device on your phone only clears local state and cache—it **does not revoke authorization on the host PC** (revoke grants under the host PC’s **Settings → Connection → Authorization**; see [LAN, GATE & Device Security](./networking-security.md)).

## Mobile Workspace Interactions

- **Single-row header & bottom sheets**: Compact top bar with Project bottom sheet, Connections trigger, and Client Settings; automatic safe-area insets.
- **Channel, Member & Task tabs**: Switch smoothly between chat, member tree, and tasks (pinch-to-zoom supported on the task DAG).
- **Collapsible composer & click-to-reply**: Collapse the composer for extra reading room; tapping an agent message when no recipients are selected automatically picks that sender and expands the composer.
- **Remote directory picker & photo upload**: Browse the remote PC’s filesystem when adding Projects and attach images directly from your device gallery.

## Isolated Client Settings

Mobile hides the controlled PC’s system settings. Tapping the settings gear opens local **Client Settings** (native view on Android, `/client-settings` on Mobile Web):

- Configure theme, language, Auto Read Aloud (native `TextToSpeech` on Android; browser Web Speech API on Mobile Web / PWA), default pairing device label (default `Conflua Android from <device>` on Android), and check About / app updates.
- Preferences persist strictly on your phone across PCs and channels—**never overwritten by or written back to a host PC**.

## Mobile Web & Standalone PWA

Open a host PC’s LAN URL or GATE link in iOS Safari or Android Chrome and choose **Add to Home Screen** / **Install app**:

- **Foreground reconnect & keyboard viewport lock**: Automatically checks and reconnects WebSocket event streams after unlocking or resuming, while guarding against soft-keyboard viewport overflow.
- **Pure browser boundary**: Due to browser same-origin rules and non-secure HTTP LAN contexts, pure browsers / PWAs cannot share a client key across `http://<LAN>` and `https://<GATE>`, so each transport requires its own pairing approval.
- **Service Worker boundary**: To prevent cross-device data leaks or stale grant states, the Service Worker never caches `/api/*`, `/gate/*`, `/lan/*`, `/local/*`, or WebSocket streams; an active network connection and online host PC are required.
