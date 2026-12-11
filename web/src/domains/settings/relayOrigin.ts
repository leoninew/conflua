export function normalizePcGatewayUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || /[\s#\\]/.test(trimmed)) {
    return null;
  }
  const normalized = trimmed.replace(/\/+$/, "");
  let url: URL;
  try {
    url = new URL(normalized);
  } catch {
    return null;
  }
  if (
    !["http:", "https:"].includes(url.protocol) ||
    !url.hostname ||
    url.origin === "null" ||
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    url.port === "0"
  ) {
    return null;
  }
  return normalized;
}
