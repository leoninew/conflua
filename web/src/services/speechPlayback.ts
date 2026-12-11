import { readonly, ref } from "vue";

import {
  canAndroidSpeak,
  speakAndroidText,
  stopAndroidSpeaking,
  subscribeAndroidSpeechState,
  type AndroidSpeechStateDetail,
} from "@/services/capacitorShell";
import {
  CLIENT_AUTO_READ_STORAGE_KEY,
  readClientAutoReadPreference,
  writeClientAutoReadPreference,
} from "@/services/clientPreferences";
import { detectSpeechLang, prepareSpeechText, splitSpeechChunks } from "@/services/speechText";

export const AUTO_READ_STORAGE_KEY = CLIENT_AUTO_READ_STORAGE_KEY;

interface QueuedSpeechItem {
  messageId: string;
  chunks: string[];
  lang: string;
}

const autoReadEnabled = ref<boolean>(readClientAutoReadPreference());
const speakingMessageId = ref<string | null>(null);

let queue: QueuedSpeechItem[] = [];
let activeItem: QueuedSpeechItem | null = null;
let activeChunkIndex = 0;
let activeAndroidUtteranceId: string | null = null;
let playbackGeneration = 0;
let utteranceSeq = 0;
let unsubscribeAndroidSpeech: (() => void) | null = null;

function getWebSpeechSynthesis(): SpeechSynthesis | null {
  if (typeof window === "undefined") {
    return null;
  }
  const synth = (window as Window & { speechSynthesis?: SpeechSynthesis }).speechSynthesis;
  if (
    !synth ||
    typeof synth.speak !== "function" ||
    typeof synth.cancel !== "function" ||
    typeof SpeechSynthesisUtterance === "undefined"
  ) {
    return null;
  }
  return synth;
}

export function isSpeechPlaybackSupported(): boolean {
  return canAndroidSpeak() || getWebSpeechSynthesis() !== null;
}

function ensureAndroidSpeechSubscription(): void {
  if (unsubscribeAndroidSpeech) {
    return;
  }
  unsubscribeAndroidSpeech = subscribeAndroidSpeechState(handleAndroidSpeechState);
}

function handleAndroidSpeechState(detail: AndroidSpeechStateDetail): void {
  if (!activeAndroidUtteranceId || detail.utteranceId !== activeAndroidUtteranceId) {
    return;
  }
  if (detail.state === "start") {
    return;
  }
  activeAndroidUtteranceId = null;
  if (detail.state === "stopped") {
    clearActiveState();
    return;
  }
  advanceChunk(playbackGeneration);
}

function clearActiveState(): void {
  activeItem = null;
  activeChunkIndex = 0;
  activeAndroidUtteranceId = null;
  speakingMessageId.value = null;
}

function advanceChunk(generation: number): void {
  if (generation !== playbackGeneration) {
    return;
  }
  if (!activeItem) {
    startNextQueuedItem();
    return;
  }
  activeChunkIndex += 1;
  if (activeChunkIndex < activeItem.chunks.length) {
    speakCurrentChunk(generation);
    return;
  }
  clearActiveState();
  startNextQueuedItem();
}

function speakCurrentChunk(generation: number): void {
  if (generation !== playbackGeneration || !activeItem) {
    return;
  }
  const chunk = activeItem.chunks[activeChunkIndex];
  if (!chunk) {
    advanceChunk(generation);
    return;
  }

  if (canAndroidSpeak()) {
    ensureAndroidSpeechSubscription();
    const utteranceId = `conflua-tts-${++utteranceSeq}`;
    activeAndroidUtteranceId = utteranceId;
    const accepted = speakAndroidText(utteranceId, chunk, activeItem.lang);
    if (!accepted) {
      activeAndroidUtteranceId = null;
      clearActiveState();
      startNextQueuedItem();
    }
    return;
  }

  const synth = getWebSpeechSynthesis();
  if (!synth) {
    clearActiveState();
    queue = [];
    return;
  }

  try {
    const utterance = new SpeechSynthesisUtterance(chunk);
    utterance.lang = activeItem.lang;
    utterance.onend = () => {
      advanceChunk(generation);
    };
    utterance.onerror = () => {
      advanceChunk(generation);
    };
    synth.speak(utterance);
  } catch {
    clearActiveState();
    queue = [];
  }
}

function startNextQueuedItem(): void {
  if (activeItem || queue.length === 0) {
    return;
  }
  if (!isSpeechPlaybackSupported()) {
    queue = [];
    clearActiveState();
    return;
  }
  const next = queue.shift();
  if (!next) {
    return;
  }
  activeItem = next;
  activeChunkIndex = 0;
  speakingMessageId.value = next.messageId;
  const generation = ++playbackGeneration;
  speakCurrentChunk(generation);
}

function buildSpeechItem(
  messageId: string,
  content: string,
  fallbackLocale?: string,
): QueuedSpeechItem | null {
  const cleaned = prepareSpeechText(content);
  if (!cleaned) {
    return null;
  }
  const chunks = splitSpeechChunks(cleaned);
  if (chunks.length === 0) {
    return null;
  }
  return {
    messageId,
    chunks,
    lang: detectSpeechLang(cleaned, fallbackLocale),
  };
}

export function stopSpeech(): void {
  playbackGeneration += 1;
  queue = [];
  const hadAndroid = canAndroidSpeak();
  clearActiveState();
  if (hadAndroid) {
    stopAndroidSpeaking();
  }
  const synth = getWebSpeechSynthesis();
  if (synth) {
    try {
      synth.cancel();
    } catch {
      // Ignore cancel errors on platforms with transient speech synthesis state.
    }
  }
}

export function setAutoReadEnabled(enabled: boolean): void {
  const next = Boolean(enabled);
  autoReadEnabled.value = next;
  writeClientAutoReadPreference(next);
  if (!next) {
    stopSpeech();
  }
}

export function syncAutoReadPreference(enabled: boolean): void {
  const next = Boolean(enabled);
  autoReadEnabled.value = next;
  if (!next) {
    stopSpeech();
  }
}

export function enqueueMessageSpeech(
  messageId: string,
  content: string,
  fallbackLocale?: string,
): boolean {
  if (!isSpeechPlaybackSupported()) {
    return false;
  }
  if (activeItem?.messageId === messageId || queue.some((entry) => entry.messageId === messageId)) {
    return true;
  }
  const item = buildSpeechItem(messageId, content, fallbackLocale);
  if (!item) {
    return false;
  }
  queue.push(item);
  startNextQueuedItem();
  return true;
}

export function toggleMessageSpeech(
  messageId: string,
  content: string,
  fallbackLocale?: string,
): boolean {
  if (speakingMessageId.value === messageId) {
    stopSpeech();
    return false;
  }
  stopSpeech();
  return enqueueMessageSpeech(messageId, content, fallbackLocale);
}

export interface IncomingSpeechMessage {
  id: string;
  seq: number;
  senderId: string;
  content: string;
}

export interface IncomingSpeechPlan<T extends IncomingSpeechMessage = IncomingSpeechMessage> {
  stopCurrent: boolean;
  enqueueMessages: T[];
}

export function planIncomingSpeech<T extends IncomingSpeechMessage>(
  messages: readonly T[],
  previousSeq: number,
  resolveMemberKind: (senderId: string) => "human" | "agent" | undefined,
): IncomingSpeechPlan<T> {
  let stopCurrent = false;
  let enqueueMessages: T[] = [];
  const incoming = messages
    .filter((item) => item.seq > previousSeq)
    .sort((left, right) => left.seq - right.seq);
  for (const item of incoming) {
    const kind = resolveMemberKind(item.senderId);
    if (kind === "human") {
      stopCurrent = true;
      enqueueMessages = [];
    } else if (kind === "agent") {
      enqueueMessages.push(item);
    }
  }
  return { stopCurrent, enqueueMessages };
}

export function useSpeechPlayback() {
  return {
    autoReadEnabled: readonly(autoReadEnabled),
    speakingMessageId: readonly(speakingMessageId),
    setAutoReadEnabled,
    enqueueMessageSpeech,
    toggleMessageSpeech,
    stopSpeech,
  };
}

export function resetSpeechPlaybackForTest(): void {
  stopSpeech();
  if (unsubscribeAndroidSpeech) {
    unsubscribeAndroidSpeech();
    unsubscribeAndroidSpeech = null;
  }
  utteranceSeq = 0;
  playbackGeneration = 0;
  autoReadEnabled.value = readClientAutoReadPreference();
}
