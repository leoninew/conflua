package cn.preflite.conflua;

import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.atomic.AtomicLong;

final class DeviceAddCoordinator {

    static final class PendingAdd {
        final long generation;
        final String requestId;
        final String mode;
        final String origin;
        final String serverDeviceId;
        final String label;
        final boolean explicitLabel;
        final boolean connectNow;

        PendingAdd(
            long generation,
            String requestId,
            String mode,
            String origin,
            String serverDeviceId,
            String label,
            boolean explicitLabel,
            boolean connectNow
        ) {
            this.generation = generation;
            this.requestId = requestId;
            this.mode = mode;
            this.origin = origin;
            this.serverDeviceId = serverDeviceId != null ? serverDeviceId : "";
            this.label = label != null ? label : "";
            this.explicitLabel = explicitLabel;
            this.connectNow = connectNow;
        }

        DeviceRecords.EndpointRecord toProbeEndpoint() {
            return new DeviceRecords.EndpointRecord(
                DeviceRecords.endpointIdOf(mode, origin, serverDeviceId),
                mode,
                origin,
                serverDeviceId,
                0L,
                "unknown"
            );
        }
    }

    private final ServerProfiles profiles;
    private final DeviceConnectionController.Host host;
    private final DeviceConnectionController.ProbeRunner probeRunner;
    private final ExecutorService probeExecutor;
    private final AtomicLong requestGeneration;
    private PendingAdd pendingPermissionAdd;

    DeviceAddCoordinator(
        ServerProfiles profiles,
        DeviceConnectionController.Host host,
        DeviceConnectionController.ProbeRunner probeRunner,
        ExecutorService probeExecutor,
        AtomicLong requestGeneration
    ) {
        this.profiles = profiles;
        this.host = host;
        this.probeRunner = probeRunner;
        this.probeExecutor = probeExecutor;
        this.requestGeneration = requestGeneration;
    }

    String addDeviceAddress(
        String rawAddress,
        String label,
        boolean connectNow,
        Runnable clearOtherPendingPermission
    ) {
        GateUrlPolicy.ParsedDeviceAddress address = GateUrlPolicy.parseDeviceAddress(rawAddress);
        if (address == null) {
            return DeviceConnectionController.errorJson(GateUrlPolicy.isPureHttpsOrigin(rawAddress)
                ? "missing_server_device_id"
                : "invalid_device_address");
        }
        String sanitizedLabel = DeviceRecords.sanitizeLabel(label);
        boolean explicitLabel = !sanitizedLabel.isEmpty();
        long generation = requestGeneration.incrementAndGet();
        String requestId = "device-" + generation;
        PendingAdd pendingAdd = new PendingAdd(
            generation,
            requestId,
            address.mode,
            address.origin,
            address.serverDeviceId,
            sanitizedLabel,
            explicitLabel,
            connectNow
        );
        host.runOnUiThread(() -> {
            if (!host.isUiAlive() || generation != requestGeneration.get()) {
                return;
            }
            if (host.needsLocalNetworkPermission(pendingAdd.origin)) {
                if (clearOtherPendingPermission != null) {
                    clearOtherPendingPermission.run();
                }
                pendingPermissionAdd = pendingAdd;
                host.requestLocalNetworkPermission();
            } else {
                runAddProbe(pendingAdd);
            }
        });
        return "{\"ok\":true,\"pending\":true,\"requestId\":" + SimpleJson.quote(requestId)
            + ",\"device\":null,\"endpoint\":null"
            + ",\"shellInfo\":" + host.shellInfoJson() + "}";
    }

    boolean onLocalNetworkPermissionResult(boolean granted) {
        PendingAdd pendingAdd = pendingPermissionAdd;
        pendingPermissionAdd = null;
        if (pendingAdd == null) {
            return false;
        }
        if (!host.isUiAlive() || pendingAdd.generation != requestGeneration.get()) {
            return true;
        }
        if (granted) {
            runAddProbe(pendingAdd);
        } else {
            deliverAddFailure(
                pendingAdd,
                GatewayReachabilityProbe.ERROR_PERMISSION_DENIED,
                host.permissionRequiredMessage()
            );
        }
        return true;
    }

    void clearPendingPermission() {
        pendingPermissionAdd = null;
    }

    private void runAddProbe(PendingAdd pendingAdd) {
        if (!host.isUiAlive() || probeExecutor.isShutdown()) {
            return;
        }
        DeviceRecords.EndpointRecord probeEndpoint = pendingAdd.toProbeEndpoint();
        try {
            probeExecutor.execute(() -> {
                if (!host.isUiAlive() || pendingAdd.generation != requestGeneration.get()) {
                    return;
                }
                GatewayReachabilityProbe.Result result;
                try {
                    result = probeRunner.probe(probeEndpoint);
                } catch (RuntimeException error) {
                    result = GatewayReachabilityProbe.Result.accessFailure(
                        GatewayReachabilityProbe.ERROR_UNREACHABLE,
                        0,
                        error.getMessage(),
                        false
                    );
                }
                GatewayReachabilityProbe.Result finalResult = result != null
                    ? result
                    : GatewayReachabilityProbe.Result.accessFailure(
                        GatewayReachabilityProbe.ERROR_UNREACHABLE, 0, "Probe failed", false
                    );
                host.runOnUiThread(() -> finishAddProbe(pendingAdd, probeEndpoint, finalResult));
            });
        } catch (RejectedExecutionException ignored) {
            // Controller shutting down.
        }
    }

    private void finishAddProbe(
        PendingAdd pendingAdd,
        DeviceRecords.EndpointRecord probedEndpoint,
        GatewayReachabilityProbe.Result result
    ) {
        if (!host.isUiAlive() || pendingAdd.generation != requestGeneration.get()) {
            return;
        }
        List<DeviceRecords.EndpointRecord> candidates = Collections.singletonList(probedEndpoint);
        Map<String, GatewayReachabilityProbe.Result> results = Collections.singletonMap(
            probedEndpoint.id, result
        );
        if (!result.reachable) {
            String failureError = EndpointRouteSelector.resolveDeviceFailureError(candidates, results);
            String failureMessage = EndpointRouteSelector.resolveDeviceFailureMessage(
                host, failureError, candidates, results
            );
            deliverAddFailure(pendingAdd, failureError, failureMessage);
            return;
        }
        String resolvedServerDeviceId = GateUrlPolicy.isValidServerDeviceId(result.serverDeviceId)
            ? result.serverDeviceId
            : pendingAdd.serverDeviceId;
        String preferredLabel = pendingAdd.explicitLabel
            ? pendingAdd.label
            : DeviceRecords.sanitizeLabel(result.label);
        String endpointId = DeviceRecords.endpointIdOf(
            pendingAdd.mode, pendingAdd.origin, resolvedServerDeviceId
        );
        DeviceRecords.DeviceRecord existingDevice = profiles.findDeviceByEndpointId(endpointId);
        DeviceRecords.EndpointRecord existingEndpoint = existingDevice != null
            ? existingDevice.endpoint(endpointId)
            : null;
        if (existingEndpoint != null && "authorized".equals(existingEndpoint.authState)) {
            DeviceRecords.DeviceSelection updated = pendingAdd.explicitLabel
                ? profiles.addOrMergeDeviceEndpoint(
                    pendingAdd.mode,
                    pendingAdd.origin,
                    resolvedServerDeviceId,
                    pendingAdd.label,
                    true,
                    false
                )
                : profiles.syncEndpointState(
                    pendingAdd.mode,
                    pendingAdd.origin,
                    resolvedServerDeviceId,
                    result.label,
                    null
                );
            if (updated == null) {
                deliverAddFailure(pendingAdd, "invalid_device_address", host.deviceOfflineMessage());
                return;
            }
            host.refreshOfflineProfiles();
            if (!pendingAdd.connectNow) {
                String detail = DeviceConnectionController.buildDeviceResultDetailJson(
                    pendingAdd.requestId,
                    "add",
                    true,
                    true,
                    null,
                    null,
                    null,
                    updated.device,
                    updated.endpoint,
                    host.shellInfoJson()
                );
                host.dispatchActionResult(detail);
                return;
            }
            DeviceRecords.DeviceSelection selected = profiles.selectEndpoint(
                updated.device.id, updated.endpoint.id
            );
            host.applyActivation(selected);
            return;
        }

        DeviceConnectionController.ProvisionalEndpoint provisional =
            new DeviceConnectionController.ProvisionalEndpoint(
                pendingAdd.mode,
                pendingAdd.origin,
                resolvedServerDeviceId,
                preferredLabel,
                pendingAdd.explicitLabel,
                pendingAdd.connectNow
            );
        host.applyProvisionalActivation(provisional);
    }

    private void deliverAddFailure(PendingAdd pendingAdd, String error, String message) {
        if (!host.isUiAlive() || pendingAdd.generation != requestGeneration.get()) {
            return;
        }
        String detail = DeviceConnectionController.buildDeviceResultDetailJson(
            pendingAdd.requestId,
            "add",
            false,
            false,
            null,
            error,
            message,
            null,
            null,
            host.shellInfoJson()
        );
        host.dispatchActionResult(detail);
    }
}
