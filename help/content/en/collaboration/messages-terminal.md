# Messages, Queue, Terminal & Read Aloud

The channel timeline is where you steer your Agent Team. Conflua combines explicit message routing with real-time delivery tracking, live terminal streaming, image inspection, and optional voice playback.

## Composing, Routing & Quoting {#messages}

- **Explicit recipients**: Every message must target at least one member or group—no noisy broadcast. Pick targets in three ways:
  1. Toggle members or groups in the recipient bar above the composer;
  2. Type `@` inline to autocomplete members (works after Chinese punctuation, inline tags, and uploaded images without false triggers inside paths);
  3. **Click-to-reply**: When no recipients are currently selected, clicking an agent’s message automatically selects that sender (and expands a collapsed composer on mobile).
- **Attaching skills**: Type `/` at the start of a line, after whitespace, or after common punctuation to pick a channel skill (such as `/lead` or `/specflow`).
- **Quote replies**: Click **Quote Reply** on any message to reference it above the composer. **Quoting does not inherit recipients**—confirm who should receive the new message.
- **Images & lightbox**: Paste, drag, or upload PNG, JPEG, or WebP images (default limit 10 MiB; mobile supports picking from the photo gallery). Clicking an image opens a centered lightbox with zoom, pan, double-click/pinch gestures, multi-image navigation, and mobile back-button dismissal without triggering message selection.
- **Search**: Click the search icon in the chat header to filter channel history by keyword; clear the query to return to the live stream.

> **[Screenshot Placeholder · FIG-06]**: Channel timeline showing `@` mentions, `/` skill picker, image lightbox, the right-hand **Details | Queue** tabs, and a live member terminal drawer.

## Delivery Tracking & Message Queue

Only Agent recipients enter the delivery queue (messages addressed to the human member display directly in the timeline). The right panel offers **Details** and **Queue** tabs:

| Status | Meaning & Next Step |
| --- | --- |
| **Sending** | Conflua is dispatching the message. |
| **Queued** | Accepted by the runtime queue; the session may still be finishing a prior turn. |
| **Received** | Input reached the session. **Does not prove task completion**—wait for the member’s channel reply or check its terminal. |
| **Failed** | Inspect the failure reason in **Details**, fix the underlying issue, then decide whether to resend. |
| **Unconfirmed** | Delivery receipt timed out; inspect session activity and terminal output before resending. |

The **Queue** tab lists pending deliveries. Removing a pending queue item clears Conflua’s tracking only and does not retract input already delivered to a session; clearing Codex daemon queue entries requires explicit confirmation.

## Live Terminal & Turn Interruption

To watch commands run in real time, debug errors, or check whether an agent answered only locally:

1. Click **Terminal** from the member list or message details to open the read-only live terminal drawer.
2. Use **Clear**, **Fullscreen**, **Reconnect**, or quick **Send Message** directly from the drawer.
3. Click **Interrupt** (or run `conflua member interrupt` / `member_interrupt`) to stop only the current turn. Files already written to disk and messages already published remain intact.

## Client-Local Auto Read Aloud

Desktop, mobile Web, and Android each offer an independent, **client-local** Auto Read Aloud toggle (never synced to other devices or controlled PCs):

- **Automatic playback**: Reads incoming agent replies in the currently visible channel sentence by sentence after stripping Markdown formatting and code syntax (Web Speech API on desktop/Web, native `TextToSpeech` on Android).
- **Immediate interruption**: Stops speaking immediately when a human message arrives, when you send a message, or when you switch channels, projects, or devices.
- **Per-message replay**: When enabled, message bubbles show a speaker toggle to replay or stop individual messages on demand.
