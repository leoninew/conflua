package cn.preflite.conflua;

import java.util.List;
import java.util.Map;

final class EndpointRouteSelector {

    private EndpointRouteSelector() {}

    static int endpointRouteRank(String mode, boolean reachable, String authState) {
        if (!reachable) {
            return 4;
        }
        boolean authorized = "authorized".equals(authState);
        if ("lan".equals(mode)) {
            return authorized ? 0 : 2;
        }
        return authorized ? 1 : 3;
    }

    static DeviceRecords.EndpointRecord chooseEndpoint(
        List<DeviceRecords.EndpointRecord> endpoints,
        Map<String, GatewayReachabilityProbe.Result> results
    ) {
        DeviceRecords.EndpointRecord best = null;
        int bestRank = 5;
        for (DeviceRecords.EndpointRecord endpoint : endpoints) {
            GatewayReachabilityProbe.Result result = results.get(endpoint.id);
            String effectiveAuth = "authorized".equals(endpoint.authState)
                ? endpoint.authState
                : (result != null && !"unknown".equals(result.authState)
                    ? result.authState
                    : endpoint.authState);
            int rank = endpointRouteRank(
                endpoint.mode, result != null && result.reachable, effectiveAuth
            );
            if (rank < bestRank) {
                best = endpoint;
                bestRank = rank;
            }
        }
        return bestRank < 4 ? best : null;
    }

    static boolean canFallbackWithoutLocalNetwork(
        ServerProfiles profiles,
        DeviceConnectionController.Host host,
        DeviceConnectionController.DeviceRequest request
    ) {
        if (request.endpointId != null) {
            return false;
        }
        DeviceRecords.DeviceRecord device = profiles.getDevice(request.deviceId);
        if (device == null) {
            return false;
        }
        for (DeviceRecords.EndpointRecord endpoint : device.endpoints) {
            if (!host.needsLocalNetworkPermission(endpoint.origin)) {
                return true;
            }
        }
        return false;
    }

    static String resolveDeviceFailureError(
        List<DeviceRecords.EndpointRecord> candidates,
        Map<String, GatewayReachabilityProbe.Result> results
    ) {
        boolean allPermissionDenied = !candidates.isEmpty();
        for (DeviceRecords.EndpointRecord endpoint : candidates) {
            GatewayReachabilityProbe.Result result = results.get(endpoint.id);
            if (result == null
                || !GatewayReachabilityProbe.ERROR_PERMISSION_DENIED.equals(result.errorCode)) {
                allPermissionDenied = false;
                break;
            }
        }
        if (allPermissionDenied) {
            return GatewayReachabilityProbe.ERROR_PERMISSION_DENIED;
        }
        if (candidates.size() == 1) {
            GatewayReachabilityProbe.Result only = results.get(candidates.get(0).id);
            if (only != null && (GatewayReachabilityProbe.ERROR_SSL.equals(only.errorCode)
                || GatewayReachabilityProbe.ERROR_TIMEOUT.equals(only.errorCode)
                || GatewayReachabilityProbe.ERROR_HTTP.equals(only.errorCode))) {
                return only.errorCode;
            }
        }
        return "device_offline";
    }

    static String resolveDeviceFailureMessage(
        DeviceConnectionController.Host host,
        String failureError,
        List<DeviceRecords.EndpointRecord> candidates,
        Map<String, GatewayReachabilityProbe.Result> results
    ) {
        if (GatewayReachabilityProbe.ERROR_PERMISSION_DENIED.equals(failureError)) {
            return host.permissionRequiredMessage();
        }
        if (candidates.size() == 1
            && (GatewayReachabilityProbe.ERROR_SSL.equals(failureError)
                || GatewayReachabilityProbe.ERROR_TIMEOUT.equals(failureError)
                || GatewayReachabilityProbe.ERROR_HTTP.equals(failureError))) {
            GatewayReachabilityProbe.Result only = results.get(candidates.get(0).id);
            return formatProbeErrorMessage(host, only);
        }
        return host.deviceOfflineMessage();
    }

    static String formatProbeErrorMessage(
        DeviceConnectionController.Host host,
        GatewayReachabilityProbe.Result result
    ) {
        if (result == null || result.errorCode == null) {
            return host.deviceOfflineMessage();
        }
        return switch (result.errorCode) {
            case GatewayReachabilityProbe.ERROR_TIMEOUT -> host.timeoutErrorMessage();
            case GatewayReachabilityProbe.ERROR_HTTP -> host.httpErrorMessage(result.statusCode);
            case GatewayReachabilityProbe.ERROR_SSL -> host.sslErrorMessage();
            case GatewayReachabilityProbe.ERROR_PERMISSION_DENIED -> host.permissionRequiredMessage();
            default -> host.deviceOfflineMessage();
        };
    }

    static String resolveStartupFailureOrigin(
        ServerProfiles profiles,
        DeviceRecords.DeviceRecord device,
        List<DeviceRecords.EndpointRecord> candidates
    ) {
        DeviceRecords.EndpointRecord activeEp = profiles.activeEndpoint();
        if (device != null && activeEp != null && device.endpoint(activeEp.id) != null) {
            return activeEp.origin;
        }
        if (!candidates.isEmpty()) {
            return candidates.get(0).origin;
        }
        if (device != null && !device.endpoints.isEmpty()) {
            return device.endpoints.get(0).origin;
        }
        return "";
    }
}
