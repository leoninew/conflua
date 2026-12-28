const DEFAULT_PROBE_TIMEOUT_MS = 4000;

function decodeHtmlAttribute(value: string): string {
  return value.replaceAll("&amp;", "&");
}

function normalizeAssetUrl(raw: string, baseUrl?: string): string | null {
  const trimmed = decodeHtmlAttribute(raw).trim();
  if (!trimmed) {
    return null;
  }
  try {
    const parsed = new URL(trimmed, baseUrl ?? "http://conflua.local");
    return `${parsed.pathname}${parsed.search}`;
  } catch {
    const stripped = trimmed.split("#", 1)[0]?.trim();
    return stripped || null;
  }
}

function extractAttribute(attributes: string, name: string): string | null {
  const pattern = new RegExp(`(?:^|\\s)${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)'|([^\\s>]+))`, "i");
  const match = pattern.exec(attributes);
  if (!match) {
    return null;
  }
  return match[1] ?? match[2] ?? match[3] ?? null;
}

function finalizeFingerprint(entries: Iterable<string>): string | null {
  const sorted = [...new Set(entries)].sort();
  return sorted.length > 0 ? sorted.join("\n") : null;
}

export function extractEntryAssetFingerprint(html: string, baseUrl?: string): string | null {
  if (!html) {
    return null;
  }
  const withoutComments = html.replace(/<!--[\s\S]*?-->/g, "");
  const entries: string[] = [];

  const scriptRegex = /<script\b([^>]*)>/gi;
  let match: RegExpExecArray | null;
  while ((match = scriptRegex.exec(withoutComments)) !== null) {
    const attrs = match[1] ?? "";
    const type = extractAttribute(attrs, "type")?.trim().toLowerCase();
    if (type !== "module") {
      continue;
    }
    const src = extractAttribute(attrs, "src");
    const normalized = src ? normalizeAssetUrl(src, baseUrl) : null;
    if (normalized) {
      entries.push(`script:${normalized}`);
    }
  }

  const linkRegex = /<link\b([^>]*)>/gi;
  while ((match = linkRegex.exec(withoutComments)) !== null) {
    const attrs = match[1] ?? "";
    const rel = extractAttribute(attrs, "rel")?.trim().toLowerCase() ?? "";
    const relTokens = rel.split(/\s+/);
    if (!relTokens.includes("stylesheet")) {
      continue;
    }
    const href = extractAttribute(attrs, "href");
    const normalized = href ? normalizeAssetUrl(href, baseUrl) : null;
    if (normalized) {
      entries.push(`style:${normalized}`);
    }
  }

  return finalizeFingerprint(entries);
}

export function currentDocumentAssetFingerprint(doc?: Document): string | null {
  const targetDoc = doc ?? (typeof document !== "undefined" ? document : undefined);
  if (!targetDoc || typeof targetDoc.querySelectorAll !== "function") {
    return null;
  }
  const baseUrl =
    targetDoc.location?.href ?? (typeof window !== "undefined" ? window.location?.href : undefined);
  const entries: string[] = [];

  try {
    const scripts = targetDoc.querySelectorAll('script[type="module"][src]');
    for (const element of scripts) {
      const src = element.getAttribute("src");
      const normalized = src ? normalizeAssetUrl(src, baseUrl) : null;
      if (normalized) {
        entries.push(`script:${normalized}`);
      }
    }
    const links = targetDoc.querySelectorAll('link[rel~="stylesheet"][href]');
    for (const element of links) {
      const href = element.getAttribute("href");
      const normalized = href ? normalizeAssetUrl(href, baseUrl) : null;
      if (normalized) {
        entries.push(`style:${normalized}`);
      }
    }
  } catch {
    return null;
  }

  return finalizeFingerprint(entries);
}

function isSameOriginEntryUrl(entryUrl: string): boolean {
  if (typeof window === "undefined" || !window.location?.origin) {
    return true;
  }
  try {
    const resolved = new URL(entryUrl, window.location.origin);
    return resolved.origin === window.location.origin;
  } catch {
    return false;
  }
}

export interface CheckEntryAssetsChangedOptions {
  timeoutMs?: number;
  fetchImpl?: typeof fetch;
  document?: Document;
  currentFingerprint?: string | null;
  signal?: AbortSignal;
}

export async function checkEntryAssetsChanged(
  entryUrl = "/",
  options: CheckEntryAssetsChangedOptions = {},
): Promise<boolean> {
  const localFingerprint =
    options.currentFingerprint !== undefined
      ? options.currentFingerprint
      : currentDocumentAssetFingerprint(options.document);
  if (!localFingerprint) {
    return false;
  }
  if (!isSameOriginEntryUrl(entryUrl)) {
    return false;
  }
  const fetchFn = options.fetchImpl ?? (typeof fetch === "function" ? fetch : undefined);
  if (!fetchFn) {
    return false;
  }

  const controller = new AbortController();
  const timeoutMs = options.timeoutMs ?? DEFAULT_PROBE_TIMEOUT_MS;
  const onExternalAbort = () => controller.abort();
  if (options.signal) {
    if (options.signal.aborted) {
      return false;
    }
    options.signal.addEventListener("abort", onExternalAbort, { once: true });
  }
  const timer = setTimeout(() => controller.abort(), timeoutMs);

  try {
    const response = await fetchFn(entryUrl, {
      cache: "no-store",
      credentials: "same-origin",
      headers: { Accept: "text/html" },
      signal: controller.signal,
    });
    if (!response.ok) {
      return false;
    }
    const contentType = response.headers?.get?.("content-type")?.toLowerCase() ?? "";
    if (contentType && !contentType.includes("text/html") && !contentType.includes("xhtml")) {
      return false;
    }
    const html = await response.text();
    const baseUrl =
      typeof window !== "undefined" && window.location?.origin ? window.location.origin : undefined;
    const remoteFingerprint = extractEntryAssetFingerprint(html, baseUrl);
    if (!remoteFingerprint) {
      return false;
    }
    return remoteFingerprint !== localFingerprint;
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
    options.signal?.removeEventListener("abort", onExternalAbort);
  }
}

export function triggerServiceWorkerUpdate(): void {
  try {
    if (typeof navigator === "undefined" || !navigator.serviceWorker) {
      return;
    }
    const getRegistration = navigator.serviceWorker.getRegistration;
    if (typeof getRegistration !== "function") {
      return;
    }
    void Promise.resolve(getRegistration.call(navigator.serviceWorker))
      .then((registration) => {
        if (registration && typeof registration.update === "function") {
          return registration.update();
        }
        return undefined;
      })
      .catch(() => undefined);
  } catch {
    return;
  }
}
