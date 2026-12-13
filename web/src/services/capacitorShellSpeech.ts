import {
  callAndroidBridge,
  getAndroidShell,
  parseBridgeJsonRecord,
  subscribeAndroidWindowEvent,
} from "@/services/capacitorBridgeCore";

export const ANDROID_SPEECH_STATE_EVENT = "conflua-tts-state";

export type AndroidSpeechState = "start" | "done" | "error" | "stopped";

export interface AndroidSpeechStateDetail {
  utteranceId: string;
  state: AndroidSpeechState;
}

export function canAndroidSpeak(): boolean {
  const shell = getAndroidShell();
  return typeof shell?.speakText === "function" && typeof shell?.stopSpeaking === "function";
}

export function speakAndroidText(utteranceId: string, text: string, lang: string): boolean {
  return callAndroidBridge((shell) => {
    if (typeof shell.speakText !== "function") {
      return false;
    }
    return Boolean(shell.speakText(utteranceId, text, lang));
  }, false);
}

export function stopAndroidSpeaking(): boolean {
  return callAndroidBridge((shell) => {
    if (typeof shell.stopSpeaking !== "function") {
      return false;
    }
    shell.stopSpeaking();
    return true;
  }, false);
}

function parseAndroidSpeechState(rawDetail: unknown): AndroidSpeechStateDetail | null {
  const body = parseBridgeJsonRecord(rawDetail);
  if (!body) {
    return null;
  }
  const utteranceId = typeof body.utteranceId === "string" ? body.utteranceId.trim() : "";
  const state = body.state;
  if (
    !utteranceId ||
    (state !== "start" && state !== "done" && state !== "error" && state !== "stopped")
  ) {
    return null;
  }
  return { utteranceId, state };
}

export function subscribeAndroidSpeechState(
  listener: (detail: AndroidSpeechStateDetail) => void,
): () => void {
  return subscribeAndroidWindowEvent(ANDROID_SPEECH_STATE_EVENT, parseAndroidSpeechState, listener);
}
