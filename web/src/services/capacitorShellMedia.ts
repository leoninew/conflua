import {
  callAndroidBridge,
  getAndroidShell,
  parseBridgeJsonRecord,
  subscribeAndroidWindowEvent,
} from "@/services/capacitorBridgeCore";
import { isAndroidShell } from "@/services/capacitorShellInfo";

export const ANDROID_SHARE_RECEIVED_EVENT = "conflua-android-share-received";
export const ANDROID_VOICE_INPUT_EVENT = "conflua-android-voice-input";
export const MAX_MEDIA_BYTES = 20 * 1024 * 1024;

const VOICE_INPUT_TIMEOUT_MS = 30_000;
const ALLOWED_IMAGE_MIMES = new Set(["image/png", "image/jpeg", "image/webp", "image/gif"]);
const MIME_TO_EXT: Record<string, string> = {
  "image/png": "png",
  "image/jpeg": "jpg",
  "image/webp": "webp",
  "image/gif": "gif",
};

export interface SameOriginImagePayload {
  base64: string;
  mimeType: string;
  fileName: string;
  blob: Blob;
}

export type AndroidMediaActionResult =
  | { ok: true }
  | {
      ok: false;
      error: "unsupported" | "invalid_media" | "too_large" | "save_failed" | "share_failed";
    };

export interface AndroidSharedImage {
  name: string;
  mimeType: string;
  base64: string;
}

export interface AndroidSharedPayload {
  id: string;
  text?: string;
  images: AndroidSharedImage[];
}

export type AndroidVoiceInputResult =
  { status: "result"; text: string } | { status: "cancelled" } | { status: "error"; error: string };

function normalizeImageMimeType(raw: unknown): string | null {
  if (typeof raw !== "string") {
    return null;
  }
  const lowered = raw.split(";")[0]?.trim().toLowerCase() ?? "";
  const normalized = lowered === "image/jpg" ? "image/jpeg" : lowered;
  return ALLOWED_IMAGE_MIMES.has(normalized) ? normalized : null;
}

function sanitizeImageFileName(rawName: string | undefined, mimeType: string): string {
  const ext = MIME_TO_EXT[mimeType] ?? "png";
  const cleaned = (rawName ?? "")
    .split(/[\\/]/)
    .pop()
    ?.replace(/[^\w.-]+/g, "_")
    .replace(/^\.+/, "")
    .trim();
  if (!cleaned) {
    return `conflua-image.${ext}`;
  }
  const hasKnownExt = /\.(png|jpe?g|webp|gif)$/i.test(cleaned);
  return hasKnownExt ? cleaned : `${cleaned}.${ext}`;
}

function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  const chunkSize = 0x8000;
  let binary = "";
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const slice = bytes.subarray(i, i + chunkSize);
    binary += String.fromCharCode(...slice);
  }
  return btoa(binary);
}

function base64ToUint8Array(base64: string): Uint8Array {
  const normalized = base64.replace(/\s+/g, "");
  const binary = atob(normalized);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

function parseDataImageUrl(src: string, fallbackName?: string): SameOriginImagePayload {
  const match = /^data:(image\/[a-z0-9.+-]+)(?:;[a-z0-9_=.-]+)*;base64,([A-Za-z0-9+/=\s]+)$/i.exec(
    src,
  );
  if (!match) {
    throw new Error("Invalid data image URL.");
  }
  const mimeType = normalizeImageMimeType(match[1]);
  if (!mimeType) {
    throw new Error("Unsupported image MIME type.");
  }
  const base64Clean = match[2]!.replace(/\s+/g, "");
  const estimatedBytes = Math.floor((base64Clean.length * 3) / 4);
  if (estimatedBytes > MAX_MEDIA_BYTES) {
    throw new Error("Image exceeds maximum allowed media size.");
  }
  const bytes = base64ToUint8Array(base64Clean);
  if (bytes.byteLength === 0 || bytes.byteLength > MAX_MEDIA_BYTES) {
    throw new Error("Image size is out of allowed bounds.");
  }
  const blobBuffer = bytes.buffer.slice(
    bytes.byteOffset,
    bytes.byteOffset + bytes.byteLength,
  ) as ArrayBuffer;
  return {
    base64: base64Clean,
    mimeType,
    fileName: sanitizeImageFileName(fallbackName, mimeType),
    blob: new Blob([blobBuffer], { type: mimeType }),
  };
}

/** Fetches an image strictly from same-origin HTTP(S), blob:, or data:image/* sources up to 20 MiB. */
export async function fetchSameOriginImagePayload(
  src: string,
  fallbackName?: string,
): Promise<SameOriginImagePayload> {
  if (typeof src !== "string") {
    throw new Error("Invalid image source.");
  }
  const trimmed = src.trim();
  if (!trimmed) {
    throw new Error("Empty image source.");
  }
  if (trimmed.toLowerCase().startsWith("data:")) {
    return parseDataImageUrl(trimmed, fallbackName);
  }

  const baseHref =
    typeof window !== "undefined" && window.location?.href ? window.location.href : undefined;
  let parsedUrl: URL;
  try {
    parsedUrl = baseHref ? new URL(trimmed, baseHref) : new URL(trimmed);
  } catch {
    throw new Error("Invalid image URL.");
  }

  if (parsedUrl.protocol === "blob:") {
    // Allow same-origin WebView blob URLs.
  } else if (parsedUrl.protocol === "http:" || parsedUrl.protocol === "https:") {
    const currentOrigin = typeof window !== "undefined" ? window.location?.origin : undefined;
    if (!currentOrigin || parsedUrl.origin !== currentOrigin) {
      throw new Error("Cross-origin image URLs are blocked.");
    }
  } else {
    throw new Error("Unsupported image URL protocol.");
  }

  const response = await fetch(parsedUrl.toString(), { credentials: "same-origin" });
  if (!response.ok) {
    throw new Error(`Failed to fetch image (${response.status}).`);
  }

  const contentLengthHeader = response.headers?.get?.("content-length");
  if (contentLengthHeader) {
    const declaredLength = Number(contentLengthHeader);
    if (Number.isFinite(declaredLength) && declaredLength > MAX_MEDIA_BYTES) {
      throw new Error("Image exceeds maximum allowed media size.");
    }
  }

  const blob = await response.blob();
  if (blob.size <= 0 || blob.size > MAX_MEDIA_BYTES) {
    throw new Error("Image size is out of allowed bounds.");
  }

  const mimeType =
    normalizeImageMimeType(blob.type) ??
    normalizeImageMimeType(response.headers?.get?.("content-type"));
  if (!mimeType) {
    throw new Error("Unsupported image MIME type.");
  }

  const buffer = await blob.arrayBuffer();
  if (buffer.byteLength <= 0 || buffer.byteLength > MAX_MEDIA_BYTES) {
    throw new Error("Image size is out of allowed bounds.");
  }

  const pathNamePart = parsedUrl.protocol === "blob:" ? undefined : parsedUrl.pathname;
  return {
    base64: arrayBufferToBase64(buffer),
    mimeType,
    fileName: sanitizeImageFileName(fallbackName ?? pathNamePart, mimeType),
    blob,
  };
}

/** Returns true when running inside Android shell with image save and share bridges available. */
export function canUseAndroidMediaActions(): boolean {
  if (!isAndroidShell()) {
    return false;
  }
  const shell = getAndroidShell();
  return typeof shell?.saveImageToGallery === "function" && typeof shell?.shareImage === "function";
}

function classifyFetchError(caught: unknown): "too_large" | "invalid_media" {
  const msg = caught instanceof Error ? caught.message.toLowerCase() : "";
  if (msg.includes("exceeds") || msg.includes("bounds") || msg.includes("size")) {
    return "too_large";
  }
  return "invalid_media";
}

function parseMediaActionBridgeResponse(
  raw: unknown,
  fallbackError: "save_failed" | "share_failed",
): AndroidMediaActionResult {
  const parsed = parseBridgeJsonRecord(raw);
  if (!parsed) {
    return { ok: false, error: fallbackError };
  }
  if (parsed.ok === true) {
    return { ok: true };
  }
  if (
    parsed.error === "invalid_media" ||
    parsed.error === "too_large" ||
    parsed.error === "save_failed" ||
    parsed.error === "share_failed"
  ) {
    return { ok: false, error: parsed.error };
  }
  return { ok: false, error: fallbackError };
}

/** Saves a same-origin/blob/data image to the Android gallery via native MediaStore bridge. */
export async function saveImageViaAndroid(
  src: string,
  fallbackName?: string,
): Promise<AndroidMediaActionResult> {
  if (!canUseAndroidMediaActions()) {
    return { ok: false, error: "unsupported" };
  }
  let payload: SameOriginImagePayload;
  try {
    payload = await fetchSameOriginImagePayload(src, fallbackName);
  } catch (caught) {
    return { ok: false, error: classifyFetchError(caught) };
  }
  return callAndroidBridge(
    (shell) =>
      parseMediaActionBridgeResponse(
        shell.saveImageToGallery?.(payload.base64, payload.mimeType, payload.fileName),
        "save_failed",
      ),
    { ok: false, error: "save_failed" },
  );
}

/** Opens the Android system share sheet with a same-origin/blob/data image payload. */
export async function shareImageViaAndroid(
  src: string,
  fallbackName?: string,
): Promise<AndroidMediaActionResult> {
  if (!canUseAndroidMediaActions()) {
    return { ok: false, error: "unsupported" };
  }
  let payload: SameOriginImagePayload;
  try {
    payload = await fetchSameOriginImagePayload(src, fallbackName);
  } catch (caught) {
    return { ok: false, error: classifyFetchError(caught) };
  }
  return callAndroidBridge(
    (shell) =>
      parseMediaActionBridgeResponse(
        shell.shareImage?.(payload.base64, payload.mimeType, payload.fileName),
        "share_failed",
      ),
    { ok: false, error: "share_failed" },
  );
}

/** Downloads a same-origin/blob/data image in desktop/browser contexts without leaving object URLs leaked. */
export async function downloadImageInBrowser(src: string, fallbackName?: string): Promise<void> {
  const payload = await fetchSameOriginImagePayload(src, fallbackName);
  if (typeof document === "undefined" || typeof URL?.createObjectURL !== "function") {
    return;
  }
  const objectUrl = URL.createObjectURL(payload.blob);
  const anchor = document.createElement("a");
  anchor.href = objectUrl;
  anchor.download = payload.fileName;
  anchor.rel = "noopener";
  anchor.style.display = "none";
  document.body?.appendChild(anchor);
  try {
    anchor.click();
  } finally {
    anchor.remove?.();
    setTimeout(() => {
      URL.revokeObjectURL?.(objectUrl);
    }, 0);
  }
}

/** Returns true when Android share intake bridge is exposed. */
export function canConsumeAndroidShare(): boolean {
  if (!isAndroidShell()) {
    return false;
  }
  return typeof getAndroidShell()?.consumePendingShare === "function";
}

/** Consumes and validates one-shot pending shared text/images queued by Android MainActivity. */
export function consumeAndroidPendingShare(): AndroidSharedPayload | null {
  if (!canConsumeAndroidShare()) {
    return null;
  }
  const raw = callAndroidBridge((shell) => shell.consumePendingShare?.(), "");
  const record = parseBridgeJsonRecord(raw);
  if (!record || typeof record.id !== "string" || !record.id.trim()) {
    return null;
  }

  const text = typeof record.text === "string" ? record.text : undefined;
  const images: AndroidSharedImage[] = [];
  if (Array.isArray(record.images)) {
    for (const entry of record.images) {
      if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
        continue;
      }
      const item = entry as Record<string, unknown>;
      const mimeType = normalizeImageMimeType(item.mimeType);
      const base64 = typeof item.base64 === "string" ? item.base64.trim() : "";
      if (!mimeType || !base64) {
        continue;
      }
      images.push({
        name: sanitizeImageFileName(
          typeof item.name === "string" ? item.name : undefined,
          mimeType,
        ),
        mimeType,
        base64,
      });
    }
  }

  if ((!text || !text.trim()) && images.length === 0) {
    return null;
  }

  return {
    id: record.id.trim(),
    ...(text !== undefined ? { text } : {}),
    images,
  };
}

/** Subscribes to warm-start Android incoming share notifications. */
export function subscribeAndroidShareReceived(listener: () => void): () => void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => {};
  }
  const handler = () => {
    listener();
  };
  window.addEventListener(ANDROID_SHARE_RECEIVED_EVENT, handler);
  return () => {
    window.removeEventListener(ANDROID_SHARE_RECEIVED_EVENT, handler);
  };
}

/** Converts a validated AndroidSharedImage base64 payload into a browser File object. */
export function sharedImageToFile(image: AndroidSharedImage): File {
  const mimeType = normalizeImageMimeType(image.mimeType);
  if (!mimeType) {
    throw new Error("Unsupported shared image MIME type.");
  }
  const base64Clean = image.base64.replace(/\s+/g, "");
  const bytes = base64ToUint8Array(base64Clean);
  if (bytes.byteLength <= 0 || bytes.byteLength > MAX_MEDIA_BYTES) {
    throw new Error("Shared image exceeds maximum allowed size.");
  }
  const fileBuffer = bytes.buffer.slice(
    bytes.byteOffset,
    bytes.byteOffset + bytes.byteLength,
  ) as ArrayBuffer;
  return new File([fileBuffer], sanitizeImageFileName(image.name, mimeType), { type: mimeType });
}

/** Returns true when Android native speech recognition voice input is supported. */
export function canUseAndroidVoiceInput(): boolean {
  if (!isAndroidShell()) {
    return false;
  }
  const shell = getAndroidShell();
  if (
    typeof shell?.isVoiceInputSupported !== "function" ||
    typeof shell?.startVoiceInput !== "function"
  ) {
    return false;
  }
  return Boolean(callAndroidBridge((s) => s.isVoiceInputSupported?.(), false));
}

function nextVoiceRequestId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `voice-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

/** Launches Android native voice recognition and resolves on matching requestId event or 30s timeout. */
export async function startAndroidVoiceInput(lang = "zh-CN"): Promise<AndroidVoiceInputResult> {
  if (!canUseAndroidVoiceInput()) {
    return { status: "error", error: "unsupported" };
  }
  const shell = getAndroidShell();
  if (!shell || typeof shell.startVoiceInput !== "function") {
    return { status: "error", error: "unsupported" };
  }

  const requestId = nextVoiceRequestId();

  return new Promise<AndroidVoiceInputResult>((resolve) => {
    let settled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let stopListener: (() => void) | undefined;

    const finish = (result: AndroidVoiceInputResult): void => {
      if (settled) {
        return;
      }
      settled = true;
      if (timer !== undefined) {
        clearTimeout(timer);
        timer = undefined;
      }
      stopListener?.();
      stopListener = undefined;
      resolve(result);
    };

    timer = setTimeout(() => {
      finish({ status: "error", error: "timeout" });
    }, VOICE_INPUT_TIMEOUT_MS);

    stopListener = subscribeAndroidWindowEvent(
      ANDROID_VOICE_INPUT_EVENT,
      (rawDetail) => {
        const detail = parseBridgeJsonRecord(rawDetail);
        if (!detail || detail.requestId !== requestId) {
          return null;
        }
        if (detail.status === "result") {
          return {
            status: "result" as const,
            text: typeof detail.text === "string" ? detail.text : "",
          };
        }
        if (detail.status === "cancelled") {
          return { status: "cancelled" as const };
        }
        if (detail.status === "error") {
          return {
            status: "error" as const,
            error: typeof detail.error === "string" && detail.error ? detail.error : "voice_failed",
          };
        }
        return null;
      },
      (result) => {
        finish(result);
      },
    );

    let launchRecord: Record<string, unknown> | null = null;
    try {
      launchRecord = parseBridgeJsonRecord(shell.startVoiceInput!(requestId, lang));
    } catch {
      finish({ status: "error", error: "launch_failed" });
      return;
    }

    if (!launchRecord || launchRecord.ok !== true) {
      const errorCode =
        launchRecord && typeof launchRecord.error === "string" && launchRecord.error
          ? launchRecord.error
          : "launch_failed";
      finish({ status: "error", error: errorCode });
    }
  });
}
