import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ANDROID_SPEECH_STATE_EVENT } from "@/services/capacitorShell";
import { CLIENT_AUTO_READ_STORAGE_KEY } from "@/services/clientPreferences";
import {
  planIncomingSpeech,
  resetSpeechPlaybackForTest,
  useSpeechPlayback,
} from "@/services/speechPlayback";

function createMemoryStorage() {
  const entries = new Map<string, string>();
  return {
    entries,
    storage: {
      getItem: (key: string) => entries.get(key) ?? null,
      setItem: (key: string, value: string) => {
        entries.set(key, value);
      },
      removeItem: (key: string) => {
        entries.delete(key);
      },
    },
  };
}

class FakeUtterance {
  lang = "";
  onend: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(readonly text: string) {}
}

describe("speechPlayback", () => {
  beforeEach(() => {
    resetSpeechPlaybackForTest();
  });

  afterEach(() => {
    resetSpeechPlaybackForTest();
    vi.unstubAllGlobals();
  });

  it("defaults autoReadEnabled to false, persists client preference, and stops playback when disabled", () => {
    const { entries, storage } = createMemoryStorage();
    const spoken: FakeUtterance[] = [];
    const cancel = vi.fn();
    vi.stubGlobal("SpeechSynthesisUtterance", FakeUtterance);
    vi.stubGlobal("window", {
      localStorage: storage,
      speechSynthesis: {
        speak: vi.fn((u: FakeUtterance) => spoken.push(u)),
        cancel,
      },
    });

    resetSpeechPlaybackForTest();
    const speech = useSpeechPlayback();
    expect(speech.autoReadEnabled.value).toBe(false);

    speech.setAutoReadEnabled(true);
    expect(speech.autoReadEnabled.value).toBe(true);
    expect(entries.get(CLIENT_AUTO_READ_STORAGE_KEY)).toBe("true");

    expect(speech.enqueueMessageSpeech("m1", "第一条消息。")).toBe(true);
    expect(speech.speakingMessageId.value).toBe("m1");
    expect(spoken).toHaveLength(1);
    expect(spoken[0].lang).toBe("zh-CN");

    speech.setAutoReadEnabled(false);
    expect(speech.autoReadEnabled.value).toBe(false);
    expect(entries.get(CLIENT_AUTO_READ_STORAGE_KEY)).toBe("false");
    expect(speech.speakingMessageId.value).toBeNull();
    expect(cancel).toHaveBeenCalled();
  });

  it("queues multiple messages sequentially on Web speechSynthesis and supports toggle stop", () => {
    const { storage } = createMemoryStorage();
    const spoken: FakeUtterance[] = [];
    const cancel = vi.fn();
    vi.stubGlobal("SpeechSynthesisUtterance", FakeUtterance);
    vi.stubGlobal("window", {
      localStorage: storage,
      speechSynthesis: {
        speak: vi.fn((u: FakeUtterance) => spoken.push(u)),
        cancel,
      },
    });

    resetSpeechPlaybackForTest();
    const speech = useSpeechPlayback();

    expect(speech.enqueueMessageSpeech("m1", "First message.")).toBe(true);
    expect(speech.enqueueMessageSpeech("m2", "Second message.")).toBe(true);
    expect(speech.speakingMessageId.value).toBe("m1");
    expect(spoken).toHaveLength(1);
    expect(spoken[0].text).toBe("First message.");
    expect(spoken[0].lang).toBe("en-US");

    // Finishing m1 automatically advances to m2
    spoken[0].onend?.();
    expect(speech.speakingMessageId.value).toBe("m2");
    expect(spoken).toHaveLength(2);
    expect(spoken[1].text).toBe("Second message.");

    // Toggling the active message stops playback
    expect(speech.toggleMessageSpeech("m2", "Second message.")).toBe(false);
    expect(speech.speakingMessageId.value).toBeNull();
    expect(cancel).toHaveBeenCalled();
  });

  it("uses Android native TTS bridge when available and advances on conflua-tts-state events", () => {
    const { storage } = createMemoryStorage();
    const listeners = new Map<string, Set<(event: Event) => void>>();
    const speakText = vi.fn(() => true);
    const stopSpeaking = vi.fn();

    vi.stubGlobal("window", {
      localStorage: storage,
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android" }),
        speakText,
        stopSpeaking,
      },
      addEventListener: (type: string, fn: (event: Event) => void) => {
        const set = listeners.get(type) ?? new Set();
        set.add(fn);
        listeners.set(type, set);
      },
      removeEventListener: (type: string, fn: (event: Event) => void) => {
        listeners.get(type)?.delete(fn);
      },
    });

    const emitTts = (detail: { utteranceId: string; state: string }) => {
      for (const fn of listeners.get(ANDROID_SPEECH_STATE_EVENT) ?? []) {
        fn({ detail } as unknown as Event);
      }
    };

    resetSpeechPlaybackForTest();
    const speech = useSpeechPlayback();
    expect(speech.enqueueMessageSpeech("m1", "构建完成。")).toBe(true);
    expect(speech.speakingMessageId.value).toBe("m1");
    expect(speakText).toHaveBeenCalledTimes(1);
    const [utteranceId, text, lang] = speakText.mock.calls[0] as unknown as [
      string,
      string,
      string,
    ];
    expect(text).toBe("构建完成。");
    expect(lang).toBe("zh-CN");

    emitTts({ utteranceId, state: "start" });
    expect(speech.speakingMessageId.value).toBe("m1");

    emitTts({ utteranceId, state: "done" });
    expect(speech.speakingMessageId.value).toBeNull();

    // Stop invokes native stopSpeaking
    expect(speech.toggleMessageSpeech("m2", "继续播报。")).toBe(true);
    expect(speech.speakingMessageId.value).toBe("m2");
    speech.stopSpeech();
    expect(stopSpeaking).toHaveBeenCalled();
    expect(speech.speakingMessageId.value).toBeNull();
  });

  it("plans sequential agent speech while stopping current playback when a human message arrives", () => {
    const resolveKind = (senderId: string) => {
      if (senderId === "human-1") {
        return "human" as const;
      }
      if (senderId.startsWith("agent-")) {
        return "agent" as const;
      }
      return undefined;
    };

    const agentOnly = planIncomingSpeech(
      [
        { id: "m1", seq: 1, senderId: "agent-1", content: "old" },
        { id: "m3", seq: 3, senderId: "agent-2", content: "third" },
        { id: "m2", seq: 2, senderId: "agent-1", content: "second" },
      ],
      1,
      resolveKind,
    );
    expect(agentOnly.stopCurrent).toBe(false);
    expect(agentOnly.enqueueMessages.map((item) => item.id)).toEqual(["m2", "m3"]);

    const humanInterrupt = planIncomingSpeech(
      [
        { id: "m1", seq: 1, senderId: "agent-1", content: "old" },
        { id: "m2", seq: 2, senderId: "agent-1", content: "stale agent" },
        { id: "m3", seq: 3, senderId: "human-1", content: "new user message" },
      ],
      1,
      resolveKind,
    );
    expect(humanInterrupt.stopCurrent).toBe(true);
    expect(humanInterrupt.enqueueMessages).toEqual([]);

    const mixedBatch = planIncomingSpeech(
      [
        { id: "m2", seq: 2, senderId: "agent-1", content: "before human" },
        { id: "m3", seq: 3, senderId: "human-1", content: "user prompt" },
        { id: "m4", seq: 4, senderId: "agent-1", content: "after human 1" },
        { id: "m5", seq: 5, senderId: "agent-2", content: "after human 2" },
      ],
      1,
      resolveKind,
    );
    expect(mixedBatch.stopCurrent).toBe(true);
    expect(mixedBatch.enqueueMessages.map((item) => item.id)).toEqual(["m4", "m5"]);
  });

  it("hydrates and syncs autoReadAloud via Android clientPreferences across origins", () => {
    const { storage, entries } = createMemoryStorage();
    const nativeState = {
      synced: true,
      theme: "light",
      language: "en",
      autoReadAloud: true,
      deviceLabel: "Pixel 9",
    };
    const syncClientPreferences = vi.fn(
      (
        theme: string,
        language: string,
        _locale: string,
        autoReadAloud: boolean,
        deviceLabel: string,
      ) => {
        nativeState.theme = theme;
        nativeState.language = language;
        nativeState.autoReadAloud = autoReadAloud;
        nativeState.deviceLabel = deviceLabel;
      },
    );
    vi.stubGlobal("window", {
      localStorage: storage,
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            platform: "android",
            clientPreferences: nativeState,
          }),
        syncClientPreferences,
      },
      dispatchEvent: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    });
    resetSpeechPlaybackForTest();
    const speech = useSpeechPlayback();
    expect(speech.autoReadEnabled.value).toBe(true);
    expect(entries.get(CLIENT_AUTO_READ_STORAGE_KEY)).toBe("true");

    speech.setAutoReadEnabled(false);
    expect(speech.autoReadEnabled.value).toBe(false);
    expect(syncClientPreferences).toHaveBeenLastCalledWith("light", "en", "en", false, "Pixel 9");
  });
});
