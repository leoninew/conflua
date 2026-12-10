export type RemoteAccessStatus =
  "disabled" | "listening" | "disconnected" | "connecting" | "connected" | "auth_error" | "error";

export function accessStatusTone(
  status: RemoteAccessStatus,
): "neutral" | "success" | "warning" | "danger" {
  if (status === "listening" || status === "connected") {
    return "success";
  }
  if (status === "connecting") {
    return "warning";
  }
  if (status === "error" || status === "auth_error") {
    return "danger";
  }
  return "neutral";
}
