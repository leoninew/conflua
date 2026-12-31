import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";

export const DEFAULT_API_PROXY_TARGET = "http://127.0.0.1:9081";

const LOOPBACK_HOSTS = new Set(["127.0.0.1", "localhost", "::1", "[::1]"]);

export type ResolveViteApiProxyTargetOptions = {
  configuredTarget?: string;
  userRoot?: string;
  isProcessAlive?: (pid: number) => boolean;
};

export function isProcessAlive(pid: number): boolean {
  if (!Number.isInteger(pid) || pid <= 0) {
    return false;
  }
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    const code = (error as NodeJS.ErrnoException | undefined)?.code;
    return code === "EPERM";
  }
}

export function normalizeLoopbackHttpUrl(rawUrl: unknown): string | undefined {
  if (typeof rawUrl !== "string") {
    return undefined;
  }
  const trimmed = rawUrl.trim();
  if (!trimmed) {
    return undefined;
  }
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return undefined;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return undefined;
  }
  if (parsed.port === "0") {
    return undefined;
  }
  if (!LOOPBACK_HOSTS.has(parsed.hostname.toLowerCase())) {
    return undefined;
  }
  return parsed.origin;
}

export function readLiveRuntimeEndpointUrl(
  userRoot: string,
  checkAlive: (pid: number) => boolean = isProcessAlive,
): string | undefined {
  let raw: string;
  try {
    raw = readFileSync(path.join(userRoot, "runtime.json"), "utf8");
  } catch {
    return undefined;
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return undefined;
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return undefined;
  }
  const record = parsed as Record<string, unknown>;
  const pid = record.pid;
  if (typeof pid !== "number" || !Number.isInteger(pid) || pid <= 0) {
    return undefined;
  }
  if (!checkAlive(pid)) {
    return undefined;
  }
  return normalizeLoopbackHttpUrl(record.url);
}

export function resolveViteApiProxyTarget(options: ResolveViteApiProxyTargetOptions = {}): string {
  const configured = options.configuredTarget?.trim();
  if (configured) {
    return configured.replace(/\/+$/, "");
  }
  const userRoot = options.userRoot ?? path.join(homedir(), ".conflua");
  return readLiveRuntimeEndpointUrl(userRoot, options.isProcessAlive) ?? DEFAULT_API_PROXY_TARGET;
}
