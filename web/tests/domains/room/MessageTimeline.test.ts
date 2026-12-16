import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { Member, RoomMessage } from "@/services/roomApi";
import { resetSpeechPlaybackForTest, useSpeechPlayback } from "@/services/speechPlayback";

vi.mock("@/components/AppIcon.vue", () => ({
  default: {
    name: "AppIcon",
    props: { name: { type: String, required: true } },
    render(this: { name: string }) {
      return h("span", { "data-icon": this.name });
    },
  },
}));

vi.mock("@/domains/room/MemberActionMenuButton.vue", () => ({
  default: {
    name: "MemberActionMenuButton",
    props: { member: { type: Object, required: true } },
    render(this: { member: { name: string } }) {
      return h("span", { class: "member-stub" }, this.member.name);
    },
  },
}));

vi.mock("@/components/ImageLightbox.vue", () => ({
  default: {
    name: "ImageLightbox",
    render: () => null,
  },
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();
  return {
    ...actual,
    DropdownMenuContent: passthrough,
    DropdownMenuItem: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
  };
});

import MessageTimeline from "@/domains/room/MessageTimeline.vue";

class FakeUtterance {
  lang = "";
  onend: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(readonly text: string) {}
}

function makeMember(id: string, kind: "human" | "agent", name: string): Member {
  return {
    id,
    kind,
    sessionId: kind === "agent" ? `sess-${id}` : null,
    groupId: null,
    name,
    initials: name.slice(0, 2),
    presence: "available",
    activity: "",
    activitySource: kind === "agent" ? "codex" : "human",
    observedAt: null,
    deletedAt: null,
  };
}

function makeMessage(id: string, seq: number, senderId: string, content: string): RoomMessage {
  return {
    id,
    publicationId: `pub-${id}`,
    seq,
    senderId,
    senderName: senderId,
    content,
    mentionedMemberIds: [],
    recipientIds: [],
    replyToMessageId: null,
    createdAt: "2026-12-16T08:00:00Z",
    deliveries: [],
  };
}

function stubWebSpeech() {
  const spoken: FakeUtterance[] = [];
  const speak = vi.fn((utterance: FakeUtterance) => {
    spoken.push(utterance);
  });
  const cancel = vi.fn();
  vi.stubGlobal("SpeechSynthesisUtterance", FakeUtterance);
  vi.stubGlobal("window", {
    speechSynthesis: { speak, cancel },
  });
  return { spoken, speak, cancel };
}

function extractArticle(html: string, messageId: string): string {
  const pattern = new RegExp(`<article[^>]*data-message-id="${messageId}"[\\s\\S]*?</article>`);
  const match = html.match(pattern);
  if (!match) {
    throw new Error(`Article for ${messageId} not found in rendered HTML`);
  }
  return match[0];
}

describe("MessageTimeline speech action", () => {
  const members: Member[] = [
    makeMember("m-user", "human", "用户"),
    makeMember("m-agent", "agent", "助手"),
  ];
  const messages: RoomMessage[] = [
    makeMessage("msg-1", 1, "m-user", "第一条消息内容"),
    makeMessage("msg-2", 2, "m-agent", "Second message content"),
  ];

  async function renderTimeline(readonly = false): Promise<string> {
    const app = createSSRApp({
      render: () =>
        h(MessageTimeline, {
          readonly,
          messages,
          members,
          sessions: [],
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: false,
          loadingOlder: false,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    return renderToString(app);
  }

  beforeEach(() => {
    setActivePinia(createPinia());
    resetSpeechPlaybackForTest();
  });

  afterEach(() => {
    resetSpeechPlaybackForTest();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("hides the speech button when the runtime environment does not support speech playback", async () => {
    const html = await renderTimeline();
    expect(html).not.toContain("message-speak");
  });

  it("shows the speech button when speechSynthesis is available even with autoRead disabled and in readonly archived channels", async () => {
    stubWebSpeech();
    resetSpeechPlaybackForTest();
    expect(useSpeechPlayback().autoReadEnabled.value).toBe(false);

    const html = await renderTimeline(true);
    expect(html).toContain("message-speak");
    expect(html).toContain('data-icon="volume"');
    expect(html).not.toContain("message-reply");
  });

  it("shows the speech button when Android native TTS bridge is available", async () => {
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android" }),
        speakText: vi.fn(() => true),
        stopSpeaking: vi.fn(),
      },
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    });
    resetSpeechPlaybackForTest();

    const html = await renderTimeline();
    expect(html).toContain("message-speak");
    expect(html).toContain('data-icon="volume"');
  });

  it("highlights the active bubble and switches icon to stop while speaking, interrupts on repeat toggle, and switches across messages", async () => {
    const { spoken, speak, cancel } = stubWebSpeech();
    resetSpeechPlaybackForTest();
    const speech = useSpeechPlayback();

    // Initial idle state: both messages show volume icon without speaking highlight
    const idleHtml = await renderTimeline();
    const idleFirst = extractArticle(idleHtml, "msg-1");
    const idleSecond = extractArticle(idleHtml, "msg-2");
    expect(idleFirst).not.toContain("is-speaking");
    expect(idleFirst).not.toContain("is-active");
    expect(idleFirst).toContain('aria-pressed="false"');
    expect(idleFirst).toContain('data-icon="volume"');
    expect(idleSecond).toContain('data-icon="volume"');

    // Start speaking msg-1 -> bubble has is-speaking, button has is-active and stop icon
    expect(speech.toggleMessageSpeech(messages[0]!.id, messages[0]!.content, "zh-CN")).toBe(true);
    expect(speak).toHaveBeenCalledTimes(1);
    expect(spoken[0]?.text).toBe("第一条消息内容");

    const speakingFirstHtml = await renderTimeline();
    const activeFirst = extractArticle(speakingFirstHtml, "msg-1");
    const inactiveSecond = extractArticle(speakingFirstHtml, "msg-2");
    expect(activeFirst).toContain("is-speaking");
    expect(activeFirst).toContain("is-active");
    expect(activeFirst).toContain('aria-pressed="true"');
    expect(activeFirst).toContain('title="停止朗读"');
    expect(activeFirst).toContain('data-icon="stop"');
    expect(inactiveSecond).not.toContain("is-speaking");
    expect(inactiveSecond).toContain('aria-pressed="false"');
    expect(inactiveSecond).toContain('data-icon="volume"');

    // Toggle msg-1 again -> interrupts and stops speaking
    expect(speech.toggleMessageSpeech(messages[0]!.id, messages[0]!.content, "zh-CN")).toBe(false);
    expect(cancel).toHaveBeenCalled();
    expect(speech.speakingMessageId.value).toBeNull();

    const stoppedHtml = await renderTimeline();
    const stoppedFirst = extractArticle(stoppedHtml, "msg-1");
    expect(stoppedFirst).not.toContain("is-speaking");
    expect(stoppedFirst).not.toContain("is-active");
    expect(stoppedFirst).toContain('aria-pressed="false"');
    expect(stoppedFirst).toContain('data-icon="volume"');

    // Start msg-1, then toggle msg-2 -> interrupts msg-1 and switches highlight/icon to msg-2
    expect(speech.toggleMessageSpeech(messages[0]!.id, messages[0]!.content, "zh-CN")).toBe(true);
    cancel.mockClear();
    expect(speech.toggleMessageSpeech(messages[1]!.id, messages[1]!.content, "zh-CN")).toBe(true);
    expect(cancel).toHaveBeenCalled();
    expect(speech.speakingMessageId.value).toBe("msg-2");
    expect(spoken.at(-1)?.text).toBe("Second message content");

    const switchedHtml = await renderTimeline();
    const prevFirst = extractArticle(switchedHtml, "msg-1");
    const activeSecond = extractArticle(switchedHtml, "msg-2");
    expect(prevFirst).not.toContain("is-speaking");
    expect(prevFirst).toContain('data-icon="volume"');
    expect(activeSecond).toContain("is-speaking");
    expect(activeSecond).toContain("is-active");
    expect(activeSecond).toContain('aria-pressed="true"');
    expect(activeSecond).toContain('data-icon="stop"');
  });
});
