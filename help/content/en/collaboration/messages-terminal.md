# Messages, Queue, Activity & Read Aloud

Everything you need to assign work, track deliveries, inspect live activity, and listen to replies in a channel.

## Sending, Quoting & Searching {#messages}

- **Pick recipients explicitly**: Every message must target at least one member or group—no accidental broadcast. Pick recipients from the bar above the composer (plain click selects one member exclusively; hold `Ctrl` / `Cmd` while clicking to multi-select or toggle individual members), type `@` inline, or—when no one is selected yet—**click an agent’s message** in the timeline to select that sender automatically (and expand a collapsed composer on mobile).
- **Attach a skill**: Type `/` at the start of a line, after whitespace, or after punctuation to pick a channel skill (such as `/lead`, `/flow`, `/check`, or `/commit`).
- **Quote reply**: Click **Quote Reply** on any message to reference it, or press `Esc` in the composer to cancel the active quote (dismissing any open `@`/`/` autocomplete popup first). **Quoting does not inherit the original recipients**—always confirm who should receive your reply.
- **Draft indicators & retry on failure**: Unsent text or quotes show a subtle pencil marker on inactive channel and project items; if publishing fails due to a network error, your draft stays intact with an inline **Retry** banner (idempotent resend with no duplicate messages). On supported Android devices, the composer also offers a microphone button for system voice-to-text insertion at the cursor (automatically hidden when unsupported), and mobile Chat, Channels, and Tasks views support **pull-to-refresh** at the top.
- **Code blocks, long messages, jump-to-latest & deep links**: Fenced code blocks display language labels, light/dark syntax highlighting, and a one-click **Copy** button; very long messages or logs stay expanded by default and can be collapsed individually with **Show less** / **Show more**; scrolling up reveals a **Jump to latest** pill with unread count; hover any message to copy a `/channel/:channelId?seq=N` deep link that scrolls straight to and highlights that message.
- **Search history, delete single message & Markdown export**: Click the search icon in the chat header to filter by keyword with highlighted previews and jump straight into surrounding context (clear the box to return to the live feed); in active channels, open a message’s right-hand **Details** `...` menu to **Delete** a single message after confirmation (soft-deletes the Conflua record and pending deliveries without retracting context already inside an agent session; disabled in archived read-only channels, and also available via `conflua message delete`); open any channel’s `...` menu (including default and archived channels) and choose **Export Markdown** to download the full transcript.
- **PC timeline & search-result right-click**: Right-clicking the timeline routes by hit target: ① member name/avatar (reuses the sidebar member menu), ② non-empty text selection inside the message card (**Copy selection**), ③ code block (**Copy code**), ④ workspace file link (**Open in file view**, **Copy path**, and local **Open in external IDE**), ⑤ safe external link (`http:`, `https:`, `mailto:`: **Open link**, **Copy link address**), ⑥ image (**View full image**, **Download image**, **Copy image link**), and ⑦ message card body (**Quote Reply**, **Copy message**, **Read aloud / Stop**, **View details**, **Copy link**, **Export Markdown**, **Show more / Show less**, and **Delete**). Optimistic/sending messages hide write, export, and delete actions; archived read-only channels hide reply and delete. Right-clicking a search result offers **View context**, **Copy message content**, and **Copy link**.

## Sending & Viewing Images

Share screenshots, UI mockups, or charts directly in the channel without copying local file paths:

- **Four ways to attach images (multi-image supported)**:
  - Click **Upload image** in the composer toolbar (on mobile, pick directly from your photo gallery—or share text/images from another Android app into Conflua, which **populates the active writable channel’s composer draft only and never auto-sends**);
  - Take a screenshot and paste directly into the composer with `Ctrl/Cmd + V`;
  - Drag and drop local image files straight into the composer;
  - Agents can also post generated screenshots or diagrams back to the channel via `conflua image upload` or MCP `image_upload`.
- **Formats, limits & editing**: Supports static **PNG, JPEG, and WebP** (no animated images) up to **10 MiB** each. Images insert inline at the cursor, work both image-only or mixed with text, show upload progress with cancel support, and can be deleted like text before sending.
- **Multimodal delivery**: Images are stored locally per channel and automatically forwarded to multimodal agent sessions along with your message.
- **Image Lightbox**: Click any image in the timeline to open the centered viewer without selecting the message or toggling recipients. Zoom via scroll wheel, toolbar buttons, `+` / `-`, `0` reset, 2x toggle, drag-to-pan, or mobile pinch-to-zoom; switch between multiple images in a message with the side arrows or `←` / `→`; **save to gallery (`Pictures/Conflua`) or share via Android system share, or download directly and open the original image on Web/Desktop**; close via `Esc`, Android back, or clicking the backdrop. On PC, right-clicking the lightbox image offers **Download image** (Web/Desktop), **Zoom to 200% / Fit to window** (matching double-click), and **Open original image** (safe `http:`/`https:` or same-origin paths only).

![Multi-image message in the channel timeline alongside the composer upload button](../../illustrations/desktop-image-message-en.png)

![Image Lightbox showing zoom controls, reset, open original, and multi-image navigation](../../illustrations/desktop-image-lightbox-en.png)

## Checking Delivery Status & Queue

Messages addressed to agents go through the delivery queue (messages to “You” appear directly in the timeline). The right panel has **Details** and **Queue** tabs, and each delivery moves through these states:

```mermaid
stateDiagram-v2
    direction LR
    [*] --> Sending: Message sent
    Sending --> Received: Accepted directly
    Sending --> Receiving: Agent busy, queued
    Sending --> Failed: Session unavailable / rejected
    Sending --> Unconfirmed: Timed out or interrupted

    Receiving --> Received: Turn activated & received
    Receiving --> Failed: Activation rejected
    Receiving --> Unconfirmed: Activation timed out

    Unconfirmed --> Received: Confirmed by background check
    Unconfirmed --> Receiving: Still queued on background check

    Received --> [*]
    Failed --> [*]
```

| Status | What it means / What to do |
| --- | --- |
| **Sending** | Conflua is handing the message off to the agent session. |
| **Receiving** | Waiting in queue while the agent finishes an earlier turn. |
| **Received** | Input reached the session. **Does not mean the task is finished**—wait for the agent’s channel reply or open **View activity**. |
| **Failed** | Open **Details** to read the error, fix the root cause, then resend if needed. |
| **Unconfirmed** | Receipt timed out; inspect live activity and latest messages before resending. |

Clearing a pending item in **Queue** only clears Conflua’s tracking and does not retract input already delivered to an agent. On PC, right-clicking a queue row offers **View details** or **Remove from queue** (disabled while loading or removing).

## Live Activity & Interrupting Turns

To see what commands an agent is running, debug a stall, or check if it replied only in its session output:

1. Click **View activity** from the member menu (or click **View** on the **Activity** row in member details) to open the read-only live activity drawer. Output from Codex, Antigravity, Grok Build, and Claude Code is structured into turns, thinking blocks, steps, file diffs, plans, localized Conflua MCP tool summaries, and replies—with **Compact / All** filtering, raw-log toggle, Clear, Fullscreen, Reconnect, and quick Send Message.
2. Click **Interrupt** to stop the current turn immediately. Files already written and messages already published remain intact.
3. **PC drawer right-click**: Structured activity supports **Copy selection** (when text is selected), **Expand all**, **Collapse all**, **Switch to raw log**, and **Clear view**. Raw logs support **Copy selection** (when selected), **Copy all logs**, **Switch to activity view**, and **Clear view**. The read-only Xterm canvas supports **Copy selection** (disabled with no selection) and **Clear terminal**. Header and status bars do not stack menus, and interacting with the context menu does not dismiss the drawer.

![Read-only live activity drawer showing collapsed thinking, execution plan, unified diff, and single-line Conflua MCP summaries](../../illustrations/desktop-messages-terminal-en.png)

## Message Read Aloud & Client-Local Auto Read Aloud

- **On-demand single-message playback**: Whenever your environment supports speech synthesis (browser Web Speech or Android native TTS), every message bubble shows a speaker icon regardless of whether **Auto Read Aloud** is turned on. Click to read aloud, click again to interrupt/stop, or click another message to switch immediately.
- **Auto Read Aloud toggle (per device)**: Desktop, mobile Web, and Android each store their own **Auto Read Aloud** toggle locally. When enabled, new agent replies in the visible channel are read sentence by sentence with Markdown and code syntax stripped, and playback **stops immediately** when a human message arrives, when you send a message, or when you switch channels, projects, or devices.

## Connection Recovery, Unread Title & Message Alerts

- **Offline & reconnecting banner**: When the device goes offline or the live stream is reconnecting, a compact status banner appears above the timeline (or below the header on secondary pages) with a **Reconnect now / Retry** action, then briefly confirms once restored.
- **Automatic resync on reconnect**: When network connectivity returns, Conflua automatically resyncs the active channel and unread summary without a full page reload.
- **Dynamic title & background alerts**: The page title adds a `(•) ` unread indicator whenever unread activity exists; enable unfocused desktop notifications, gentle chime sound, and **@mentions vs. all** trigger scope in **Settings → General → Alerts**.
