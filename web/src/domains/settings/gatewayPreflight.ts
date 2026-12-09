export const DEFAULT_GATEWAY_PREFLIGHT_TIMEOUT_MS = 4500;

export interface GatewayPreflightResult {
  ok: boolean;
  reason?: "timeout" | "network";
}

export async function probeGatewayReachability(
  origin: string,
  timeoutMs = DEFAULT_GATEWAY_PREFLIGHT_TIMEOUT_MS,
  fetchImpl: typeof fetch = fetch,
): Promise<GatewayPreflightResult> {
  const controller = new AbortController();
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    controller.abort();
  }, timeoutMs);
  try {
    await fetchImpl(origin, {
      method: "GET",
      mode: "no-cors",
      cache: "no-store",
      credentials: "omit",
      signal: controller.signal,
    });
    return { ok: true };
  } catch {
    return { ok: false, reason: timedOut ? "timeout" : "network" };
  } finally {
    clearTimeout(timer);
  }
}
