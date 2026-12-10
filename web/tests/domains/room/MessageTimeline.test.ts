import { createPinia } from "pinia";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

import MessageTimeline from "@/domains/room/MessageTimeline.vue";
import {
  useTimelineStickyBottom,
  type StickyTimelineElement,
} from "@/domains/room/useTimelineStickyBottom";
import { i18n } from "@/i18n";
import { resetSpeechPlaybackForTest, useSpeechPlayback } from "@/services/speechPlayback";
import { roomFixture } from "../../fixtures/room";

class FakeResizeObserver {
  static instances: FakeResizeObserver[] = [];
  observed: unknown[] = [];
  disconnected = false;

  constructor(readonly callback: ResizeObserverCallback) {
    FakeResizeObserver.instances.push(this);
  }

  observe(target: Element): void {
    this.observed.push(target);
  }

  unobserve(): void {}

  disconnect(): void {
    this.disconnected = true;
  }

  trigger(): void {
    this.callback([], this as unknown as ResizeObserver);
  }
}

describe("MessageTimeline sticky-bottom ResizeObserver behavior", () => {
  afterEach(() => {
    FakeResizeObserver.instances = [];
    vi.unstubAllGlobals();
  });

  it("scrolls to end when height shrinks while pinned, and preserves scroll when scrolled up", () => {
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);
    const element: StickyTimelineElement = {
      scrollTop: 400,
      scrollHeight: 1000,
      clientHeight: 600,
    };
    const scrollToEnd = vi.fn(() => {
      element.scrollTop = element.scrollHeight;
    });

    const sticky = useTimelineStickyBottom(() => element, scrollToEnd);
    sticky.observe();
    expect(FakeResizeObserver.instances).toHaveLength(1);
    expect(sticky.isPinned()).toBe(true);

    // Soft keyboard opens -> container height shrinks from 600 to 300 while still scrolled at old offset
    element.clientHeight = 300;
    FakeResizeObserver.instances[0].trigger();
    expect(scrollToEnd).toHaveBeenCalledTimes(1);
    expect(element.scrollTop).toBe(1000);
    expect(sticky.isPinned()).toBe(true);

    // Tab hidden (height = 0) should be ignored without losing pinned state
    element.clientHeight = 0;
    FakeResizeObserver.instances[0].trigger();
    expect(scrollToEnd).toHaveBeenCalledTimes(1);
    expect(sticky.isPinned()).toBe(true);

    // Tab restored (height returns to 300) and user scrolls up manually
    element.clientHeight = 300;
    FakeResizeObserver.instances[0].trigger();
    element.scrollTop = 100;
    sticky.syncPinned();
    expect(sticky.isPinned()).toBe(false);

    // Shrinking again while user is reading history must NOT jump to bottom
    element.clientHeight = 200;
    FakeResizeObserver.instances[0].trigger();
    expect(scrollToEnd).toHaveBeenCalledTimes(1);

    sticky.disconnect();
    expect(FakeResizeObserver.instances[0].disconnected).toBe(true);
  });

  it("degrades safely when ResizeObserver is unavailable", () => {
    vi.stubGlobal("ResizeObserver", undefined);
    const element: StickyTimelineElement = {
      scrollTop: 400,
      scrollHeight: 1000,
      clientHeight: 600,
    };
    const scrollToEnd = vi.fn();

    const sticky = useTimelineStickyBottom(() => element, scrollToEnd);
    expect(() => sticky.observe()).not.toThrow();
    expect(() => sticky.disconnect()).not.toThrow();
  });
});

describe("MessageTimeline bubble actions", () => {
  afterEach(() => {
    resetSpeechPlaybackForTest();
    i18n.global.locale.value = "en";
    vi.unstubAllGlobals();
  });

  async function renderTimeline(): Promise<string> {
    const fixture = roomFixture();
    const app = createSSRApp({
      render: () =>
        h(MessageTimeline, {
          messages: fixture.messages,
          members: fixture.members,
          sessions: fixture.sessions,
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: false,
          loadingOlder: false,
        }),
    });
    app.use(createPinia());
    app.use(i18n);
    return renderToString(app);
  }

  it("removes the info details icon and toggles the speaker icon based on auto-read setting", async () => {
    i18n.global.locale.value = "zh-CN";
    resetSpeechPlaybackForTest();
    const speech = useSpeechPlayback();
    expect(speech.autoReadEnabled.value).toBe(false);

    const disabledHtml = await renderTimeline();
    expect(disabledHtml).not.toContain("message-details");
    expect(disabledHtml).not.toContain("message-speak");

    speech.setAutoReadEnabled(true);
    const enabledHtml = await renderTimeline();
    expect(enabledHtml).not.toContain("message-details");
    expect(enabledHtml).toContain("message-speak");
    expect(enabledHtml).toContain('title="朗读"');
  });
});
