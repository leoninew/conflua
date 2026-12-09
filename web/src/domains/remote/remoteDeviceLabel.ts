export interface KnownInstanceLabel {
  instanceId: string;
  label?: string;
}

/** Resolves the display label for a LAN connection from custom, shell, host, and fallback sources. */
export function resolveLanDeviceLabel(options: {
  lanLabel?: string;
  gatewayLabel?: string;
  hostname?: string;
  instanceId?: string;
  fallback: string;
}): string {
  return (
    options.lanLabel ||
    options.gatewayLabel ||
    options.hostname ||
    options.instanceId ||
    options.fallback
  );
}

/** Resolves the display label for a Gate instance from saved labels, instance ID, or fallback text. */
export function resolveGateDeviceLabel(options: {
  knownInstances: readonly KnownInstanceLabel[];
  instanceId?: string;
  fallback?: string;
}): string {
  const knownLabel = options.knownInstances.find(
    (entry) => entry.instanceId === options.instanceId,
  )?.label;
  return knownLabel || options.instanceId || options.fallback || "";
}
