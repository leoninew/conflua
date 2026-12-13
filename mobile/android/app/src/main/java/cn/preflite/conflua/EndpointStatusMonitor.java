package cn.preflite.conflua;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.atomic.AtomicLong;

final class EndpointStatusMonitor {

    private final ServerProfiles profiles;
    private final DeviceConnectionController.Host host;
    private final DeviceConnectionController.ProbeRunner probeRunner;
    private final ExecutorService probeExecutor;
    private final AtomicLong statusProbeGeneration = new AtomicLong(0);
    private final Map<String, String> cachedStatuses = new LinkedHashMap<>();

    EndpointStatusMonitor(
        ServerProfiles profiles,
        DeviceConnectionController.Host host,
        DeviceConnectionController.ProbeRunner probeRunner,
        ExecutorService probeExecutor
    ) {
        this.profiles = profiles;
        this.host = host;
        this.probeRunner = probeRunner;
        this.probeExecutor = probeExecutor;
    }

    void cancel() {
        statusProbeGeneration.incrementAndGet();
    }

    void probeAllEndpoints() {
        if (!host.isUiAlive() || probeExecutor.isShutdown()) {
            return;
        }
        long generation = statusProbeGeneration.incrementAndGet();
        List<DeviceRecords.DeviceRecord> devices = profiles.listDevices();
        for (DeviceRecords.DeviceRecord device : devices) {
            for (DeviceRecords.EndpointRecord endpoint : device.endpoints) {
                launchPassiveStatusProbe(endpoint, generation);
            }
        }
    }

    void probeSingleEndpoint(String deviceId, String endpointId) {
        if (!host.isUiAlive() || probeExecutor.isShutdown()) {
            return;
        }
        DeviceRecords.DeviceRecord device = profiles.findDeviceByIdOrServerDeviceId(deviceId);
        if (device == null || device.endpoints.isEmpty()) {
            return;
        }
        DeviceRecords.EndpointRecord endpoint = (endpointId != null && !endpointId.trim().isEmpty())
            ? device.endpoint(endpointId.trim())
            : device.endpoints.get(0);
        if (endpoint == null) {
            return;
        }
        long generation = statusProbeGeneration.get();
        launchPassiveStatusProbe(endpoint, generation);
    }

    void recordAndNotifyStatus(String endpointId, String status) {
        if (endpointId == null || endpointId.trim().isEmpty()) {
            return;
        }
        String trimmedId = endpointId.trim();
        String trimmedStatus = status != null ? status.trim() : "";
        synchronized (cachedStatuses) {
            if (trimmedStatus.isEmpty()) {
                cachedStatuses.remove(trimmedId);
            } else {
                cachedStatuses.put(trimmedId, trimmedStatus);
            }
        }
        host.onEndpointOnlineStatus(trimmedId, trimmedStatus);
    }

    Map<String, String> snapshotStatuses() {
        synchronized (cachedStatuses) {
            return new LinkedHashMap<>(cachedStatuses);
        }
    }

    private void launchPassiveStatusProbe(DeviceRecords.EndpointRecord endpoint, long generation) {
        if (endpoint == null || host.needsLocalNetworkPermission(endpoint.origin)) {
            return;
        }
        host.runOnUiThread(() -> {
            if (host.isUiAlive() && generation == statusProbeGeneration.get()) {
                recordAndNotifyStatus(endpoint.id, "checking");
            }
        });
        try {
            probeExecutor.execute(() -> {
                if (!host.isUiAlive() || generation != statusProbeGeneration.get()) {
                    return;
                }
                GatewayReachabilityProbe.Result result;
                try {
                    result = probeRunner.probe(endpoint);
                } catch (RuntimeException error) {
                    result = GatewayReachabilityProbe.Result.accessFailure(
                        GatewayReachabilityProbe.ERROR_UNREACHABLE,
                        0,
                        error.getMessage(),
                        false
                    );
                }
                boolean reachable = result != null && result.reachable;
                if (reachable) {
                    profiles.syncEndpointState(
                        endpoint.mode, endpoint.origin, result.serverDeviceId, result.label, null
                    );
                }
                String status = reachable ? "online" : "offline";
                host.runOnUiThread(() -> {
                    if (host.isUiAlive() && generation == statusProbeGeneration.get()) {
                        if (reachable) {
                            host.refreshOfflineProfiles();
                        }
                        recordAndNotifyStatus(endpoint.id, status);
                    }
                });
            });
        } catch (RejectedExecutionException ignored) {
            // Controller shutting down.
        }
    }
}
