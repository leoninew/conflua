import type { MessageDescriptor } from "@/i18n";
import { ApiClientError } from "@/services/api";
import { checkGateAccess } from "@/services/pairingApi";
import type { RemoteInstanceRecord } from "@/services/remoteContext";

export const SUPPORTED_CONNECTION_ERRORS = new Set([
  "invalid_device_routing",
  "device_offline",
  "device_not_found",
  "upstream_timeout",
  "network_error",
]);

export function resolveSupportedConnectionErrorCode(
  queryError: unknown,
  lastErrorCode: string | undefined,
): string | undefined {
  const raw = (typeof queryError === "string" ? queryError.trim() : "") || lastErrorCode || "";
  return SUPPORTED_CONNECTION_ERRORS.has(raw) ? raw : undefined;
}

export function resolveFailedGateDeviceLabel(
  failedInstance: string | undefined,
  knownInstances: readonly RemoteInstanceRecord[],
): string | undefined {
  if (!failedInstance) {
    return undefined;
  }
  return (
    knownInstances.find((item) => item.serverDeviceId === failedInstance)?.label || failedInstance
  );
}

export function buildUnreachableToastMessage(deviceLabel?: string): MessageDescriptor {
  const cleanLabel =
    deviceLabel && !/^https?:\/\//i.test(deviceLabel.trim()) ? deviceLabel.trim() : "";
  return cleanLabel
    ? { key: "remote.unreachableToast", params: { device: cleanLabel } }
    : { key: "remote.unreachableToastGeneric" };
}

export function formatConnectionErrorBannerText(
  t: (key: string, params?: Record<string, string | number>) => string,
  code: string,
  deviceLabel?: string,
): string {
  if (code === "invalid_device_routing") {
    return t("errors.invalid_device_routing");
  }
  const cleanLabel =
    deviceLabel && !/^https?:\/\//i.test(deviceLabel.trim()) ? deviceLabel.trim() : "";
  if (
    code === "device_offline" ||
    code === "device_not_found" ||
    code === "upstream_timeout" ||
    code === "network_error"
  ) {
    return cleanLabel
      ? t("remote.unreachableNotice", { device: cleanLabel })
      : t("remote.unreachableNoticeGeneric");
  }
  return t(`errors.${code}`);
}

export type GateRetryProbeOutcome =
  { outcome: "authorized" | "unpaired" | "revoked" } | { outcome: "failed"; errorCode: string };

export async function probeGateConnectionRetry(
  serverDeviceId: string,
): Promise<GateRetryProbeOutcome> {
  try {
    const result = await checkGateAccess(serverDeviceId);
    if (result.state === "offline") {
      return { outcome: "failed", errorCode: "device_offline" };
    }
    return { outcome: result.state };
  } catch (caught) {
    if (caught instanceof ApiClientError && caught.kind === "http_error") {
      if (caught.code === "grant_revoked") {
        return { outcome: "revoked" };
      }
      if (caught.code === "grant_missing") {
        return { outcome: "unpaired" };
      }
      if (
        caught.code === "device_not_found" ||
        caught.code === "upstream_timeout" ||
        caught.code === "device_offline"
      ) {
        return { outcome: "failed", errorCode: caught.code };
      }
      return { outcome: "failed", errorCode: "device_offline" };
    }
    if (caught instanceof ApiClientError && caught.kind === "network_error") {
      return { outcome: "failed", errorCode: "network_error" };
    }
    return { outcome: "failed", errorCode: "upstream_timeout" };
  }
}
