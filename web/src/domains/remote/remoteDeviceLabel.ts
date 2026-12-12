export interface KnownInstanceLabel {
  serverDeviceId: string;
  label?: string;
}

/** Resolves the display label for a LAN connection from custom, shell, host, and fallback sources. */
export function resolveLanDeviceLabel(options: {
  lanLabel?: string;
  gatewayLabel?: string;
  hostname?: string;
  serverDeviceId?: string;
  fallback: string;
}): string {
  return (
    options.lanLabel ||
    options.gatewayLabel ||
    options.hostname ||
    options.serverDeviceId ||
    options.fallback
  );
}

/** Resolves the display label for a Gate instance from saved labels, server device ID, or fallback text. */
export function resolveGateDeviceLabel(options: {
  knownInstances: readonly KnownInstanceLabel[];
  serverDeviceId?: string;
  fallback?: string;
}): string {
  const knownLabel = options.knownInstances.find(
    (entry) => entry.serverDeviceId === options.serverDeviceId,
  )?.label;
  return knownLabel || options.serverDeviceId || options.fallback || "";
}
