export const SERVER_DEVICE_ID_PATTERN = /^[a-zA-Z0-9_-]{4,32}$/;

export function isValidServerDeviceId(value: unknown): value is string {
  return typeof value === "string" && SERVER_DEVICE_ID_PATTERN.test(value);
}

export function normalizeEndpointOrigin(raw: string): string {
  return raw
    .trim()
    .replace(/[?#].*$/, "")
    .replace(/\/+$/, "");
}

export function formatCompactPeerAddress(rawUrl: string): string {
  return normalizeEndpointOrigin(rawUrl).replace(/^https?:\/\//i, "");
}
