# Messages, Queue, Terminal & Read Aloud

Everything you need to assign work, track deliveries, inspect live terminals, and listen to replies in a channel.

## Sending, Quoting & Searching {#messages}

- **Pick recipients explicitly**: Every message must target at least one member or group—no accidental broadcast. Pick recipients from the bar above the composer, type `@` inline, or—when no one is selected yet—**click an agent’s message** in the timeline to select that sender automatically (and expand a collapsed composer on mobile).
- **Attach a skill**: Type `/` at the start of a line, after whitespace, or after punctuation to pick a channel skill (such as `/lead` or `/specflow`).
- **Quote reply**: Click **Quote Reply** on any message to reference it. **Quoting does not inherit the original recipients**—always confirm who should receive your reply.
- **Search history**: Click the search icon in the chat header to filter by keyword; clear the box to return to the live feed.

## Sending & Viewing Images

Share screenshots, UI mockups, or charts directly in the channel without copying local file paths:

- **Four ways to attach images (multi-image supported)**:
  - Click **Upload image** in the composer toolbar (on mobile, pick directly from your photo gallery);
  - Take a screenshot and paste directly into the composer with `Ctrl/Cmd + V`;
  - Drag and drop local image files straight into the composer;
  - Agents can also post generated screenshots or diagrams back to the channel via `conflua image upload` or MCP `image_upload`.
- **Formats, limits & editing**: Supports static **PNG, JPEG, and WebP** (no animated images) up to **10 MiB** each. Images insert inline at the cursor, work both image-only or mixed with text, show upload progress with cancel support, and can be deleted like text before sending.
- **Multimodal delivery**: Images are stored locally per channel and automatically forwarded to multimodal agent sessions along with your message.
- **Image Lightbox**: Click any image in the timeline to open the centered viewer without selecting the message or toggling recipients. Zoom via scroll wheel, toolbar buttons, `+` / `-`, `0` reset, 2x toggle, drag-to-pan, or mobile pinch-to-zoom; switch between multiple images in a message with the side arrows or `←` / `→`; open the original image on desktop/web; close via `Esc`, Android back, or clicking the backdrop.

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
| **Received** | Input reached the session. **Does not mean the task is finished**—wait for the agent’s channel reply or check its terminal. |
| **Failed** | Open **Details** to read the error, fix the root cause, then resend if needed. |
| **Unconfirmed** | Receipt timed out; inspect the terminal and latest messages before resending. |

Clearing a pending item in **Queue** only clears Conflua’s tracking and does not retract input already delivered to an agent.

## Live Terminal & Interrupting Turns

To see what commands an agent is running, debug a stall, or check if it replied only in its terminal:

1. Click **Terminal** from the member list or message details to open the live read-only terminal drawer (supports Clear, Fullscreen, Reconnect, and quick Send Message).
2. Click **Interrupt** to stop the current turn immediately. Files already written and messages already published remain intact.

![Read-only live terminal drawer showing real command output and MCP message publication](../../illustrations/desktop-messages-terminal-en.png)

## Client-Local Auto Read Aloud

Desktop, mobile Web, and Android each have an independent **Auto Read Aloud** toggle stored locally on that device:

- **Automatic playback**: Reads new agent replies in the visible channel sentence by sentence after stripping Markdown and code syntax.
- **Instant stop**: Stops speaking immediately when a human message arrives, when you send a message, or when you switch channels, projects, or devices.
- **Single-message replay**: When enabled, message bubbles show a speaker icon to replay or stop any individual message.
