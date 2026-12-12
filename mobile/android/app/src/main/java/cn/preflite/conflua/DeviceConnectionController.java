package cn.preflite.conflua;

import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import java.util.concurrent.atomic.AtomicLong;

final class DeviceConnectionController {

    private static final long PROBE_BARRIER_TIMEOUT_SECONDS = 10L;

    interface ProbeRunner {
        GatewayReachabilityProbe.Result probe(ServerProfiles.EndpointRecord endpoint);
    }

    interface Host {
        boolean isUiAlive();

        boolean hasFailedPage();

        boolean isNetworkReady();

        boolean needsLocalNetworkPermission(String origin);

        void requestLocalNetworkPermission();

        void runOnUiThread(Runnable task);

        void refreshOfflineProfiles();

        void setOfflinePanelPending(String deviceId);

        void applyActivation(ServerProfiles.DeviceSelection selection);

        void applyProvisionalActivation(ProvisionalEndpoint provisional);

        default void recordProvisionalPending(ProvisionalEndpoint provisional) {}

        void dispatchActionResult(String detailJson);

        void onStartupProbeFailed(
            String deviceId,
            String deviceLabel,
            String origin,
            String errorCode,
            String message,
            boolean permissionDenied
        );

        default void onEndpointOnlineStatus(String endpointId, String status) {}

        String shellInfoJson();

        String permissionRequiredMessage();

        String deviceOfflineMessage();

        String sslErrorMessage();

        String timeoutErrorMessage();

        String httpErrorMessage(int statusCode);
    }

    static final class ProvisionalEndpoint {
        final String mode;
        final String origin;
        final String serverDeviceId;
        final String label;
        final boolean explicitLabel;
        final boolean connectNow;

        ProvisionalEndpoint(
            String mode,
            String origin,
            String serverDeviceId,
            String label,
            boolean explicitLabel,
            boolean connectNow
        ) {
            this.mode = mode;
            this.origin = origin;
            this.serverDeviceId = serverDeviceId != null ? serverDeviceId : "";
            this.label = label != null ? label : "";
            this.explicitLabel = explicitLabel;
            this.connectNow = connectNow;
        }

        String endpointId() {
            return ServerProfiles.endpointIdOf(mode, origin, serverDeviceId);
        }

        String entryUrl() {
            return "gate".equals(mode) ? origin + "/?device=" + serverDeviceId : origin;
        }

        boolean matches(String candidateMode, String candidateOrigin, String candidateServerDeviceId) {
            if (!mode.equals(candidateMode) || !origin.equals(candidateOrigin)) {
                return false;
            }
            if ("gate".equals(mode)) {
                return serverDeviceId.equals(candidateServerDeviceId);
            }
            return serverDeviceId.isEmpty()
                || candidateServerDeviceId == null
                || candidateServerDeviceId.isEmpty()
                || serverDeviceId.equals(candidateServerDeviceId);
        }

        ServerProfiles.EndpointRecord toEphemeralEndpoint(String authState) {
            return new ServerProfiles.EndpointRecord(
                endpointId(),
                mode,
                origin,
                serverDeviceId,
                System.currentTimeMillis(),
                authState
            );
        }

        ServerProfiles.DeviceRecord toEphemeralDevice(ServerProfiles.EndpointRecord endpoint) {
            String resolvedLabel = !label.isEmpty()
                ? label
                : ("gate".equals(mode) && !serverDeviceId.isEmpty()
                    ? serverDeviceId
                    : GateUrlPolicy.defaultLabelForOrigin(origin));
            String deviceId = !serverDeviceId.isEmpty()
                ? ServerProfiles.uuidOf("device:" + serverDeviceId)
                : endpoint.id;
            return new ServerProfiles.DeviceRecord(
                deviceId,
                serverDeviceId,
                resolvedLabel,
                explicitLabel && !label.isEmpty(),
                endpoint.lastUsedAt,
                Collections.singletonList(endpoint)
            );
        }
    }

    static final class PendingAdd {
        final long generation;
        final String requestId;
        final String mode;
        final String origin;
        final String serverDeviceId;
        final String label;
        final boolean explicitLabel;
        final boolean connectNow;
        final boolean fromPanel;

        PendingAdd(
            long generation,
            String requestId,
            String mode,
            String origin,
            String serverDeviceId,
            String label,
            boolean explicitLabel,
            boolean connectNow,
            boolean fromPanel
        ) {
            this.generation = generation;
            this.requestId = requestId;
            this.mode = mode;
            this.origin = origin;
            this.serverDeviceId = serverDeviceId != null ? serverDeviceId : "";
            this.label = label != null ? label : "";
            this.explicitLabel = explicitLabel;
            this.connectNow = connectNow;
            this.fromPanel = fromPanel;
        }

        ServerProfiles.EndpointRecord toProbeEndpoint() {
            return new ServerProfiles.EndpointRecord(
                ServerProfiles.endpointIdOf(mode, origin, serverDeviceId),
                mode,
                origin,
                serverDeviceId,
                0L,
                "unknown"
            );
        }
    }

    static final class DeviceRequest {
        final long generation;
        final String requestId;
        final String action;
        final String deviceId;
        final String endpointId;
        final boolean connectNow;
        final boolean fromPanel;
        final boolean skipLocalNetwork;

        DeviceRequest(
            long generation,
            String requestId,
            String action,
            String deviceId,
            String endpointId,
            boolean connectNow,
            boolean fromPanel,
            boolean skipLocalNetwork
        ) {
            this.generation = generation;
            this.requestId = requestId;
            this.action = action;
            this.deviceId = deviceId;
            this.endpointId = endpointId;
            this.connectNow = connectNow;
            this.fromPanel = fromPanel;
            this.skipLocalNetwork = skipLocalNetwork;
        }

        DeviceRequest withoutLocalNetwork() {
            return new DeviceRequest(
                generation, requestId, action, deviceId, endpointId, connectNow, fromPanel, true
            );
        }
    }

    private final ServerProfiles profiles;
    private final Host host;
    private final ProbeRunner probeRunner;
    private final ExecutorService probeExecutor;
    private final AtomicLong requestGeneration = new AtomicLong(0);
    private final AtomicLong statusProbeGeneration = new AtomicLong(0);
    private DeviceRequest pendingPermissionRequest;
    private PendingAdd pendingPermissionAdd;

    DeviceConnectionController(
        ServerProfiles profiles,
        Host host,
        GatewayReachabilityProbe reachabilityProbe
    ) {
        this(
            profiles,
            host,
            endpoint -> "lan".equals(endpoint.mode)
                ? reachabilityProbe.probeLanAccess(endpoint.origin)
                : reachabilityProbe.probeGateAccess(endpoint.origin, endpoint.serverDeviceId),
            Executors.newCachedThreadPool(task -> {
                Thread thread = new Thread(task, "conflua-device-probe");
                thread.setDaemon(true);
                return thread;
            })
        );
    }

    DeviceConnectionController(
        ServerProfiles profiles,
        Host host,
        ProbeRunner probeRunner,
        ExecutorService probeExecutor
    ) {
        this.profiles = profiles;
        this.host = host;
        this.probeRunner = probeRunner;
        this.probeExecutor = probeExecutor;
    }

    String addDeviceAddress(String rawAddress, String label, boolean connectNow, boolean fromPanel) {
        GateUrlPolicy.ParsedDeviceAddress address = GateUrlPolicy.parseDeviceAddress(rawAddress);
        if (address == null) {
            return errorJson(GateUrlPolicy.isPureHttpsOrigin(rawAddress)
                ? "missing_server_device_id"
                : "invalid_device_address");
        }
        String sanitizedLabel = ServerProfiles.sanitizeLabel(label);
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
            connectNow,
            fromPanel
        );
        host.runOnUiThread(() -> {
            if (!host.isUiAlive() || generation != requestGeneration.get()) {
                return;
            }
            if (host.needsLocalNetworkPermission(pendingAdd.origin)) {
                pendingPermissionRequest = null;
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

    String connectDevice(String deviceId, String endpointId, boolean fromPanel) {
        ServerProfiles.DeviceRecord device = profiles.getDevice(deviceId);
        if (device == null || (endpointId != null && device.endpoint(endpointId) == null)) {
            return errorJson("not_found");
        }
        if (endpointId == null && device.endpoints.size() == 1) {
            ServerProfiles.EndpointRecord endpoint = device.endpoints.get(0);
            if (!fromPanel && endpoint.origin.equals(profiles.activeOrigin()) && !host.hasFailedPage()) {
                ServerProfiles.DeviceSelection selected = profiles.selectEndpoint(deviceId, endpoint.id);
                return deviceResponse(selected, null, null, true);
            }
            endpointId = endpoint.id;
        }
        return enqueueDeviceRequest("connect", deviceId, endpointId, true, fromPanel);
    }

    String connectDeviceForStartup(String deviceId) {
        ServerProfiles.DeviceRecord device = profiles.getDevice(deviceId);
        if (device == null || device.endpoints.isEmpty()) {
            host.runOnUiThread(() -> {
                if (host.isUiAlive()) {
                    host.onStartupProbeFailed(
                        deviceId != null ? deviceId : "",
                        "",
                        "",
                        "not_found",
                        host.deviceOfflineMessage(),
                        false
                    );
                }
            });
            return errorJson("not_found");
        }
        return enqueueDeviceRequest("startup", deviceId, null, true, false);
    }

    boolean onLocalNetworkPermissionResult(boolean granted) {
        PendingAdd pendingAdd = pendingPermissionAdd;
        pendingPermissionAdd = null;
        if (pendingAdd != null) {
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
        DeviceRequest request = pendingPermissionRequest;
        pendingPermissionRequest = null;
        if (request == null) {
            return false;
        }
        if (!host.isUiAlive() || request.generation != requestGeneration.get()) {
            return true;
        }
        if (granted) {
            runDeviceRequest(request);
        } else if (canFallbackWithoutLocalNetwork(request)) {
            runDeviceRequest(request.withoutLocalNetwork());
        } else {
            ServerProfiles.DeviceRecord device = profiles.getDevice(request.deviceId);
            List<ServerProfiles.EndpointRecord> candidates =
                device != null ? device.endpoints : Collections.emptyList();
            deliverDeviceFailure(
                request,
                GatewayReachabilityProbe.ERROR_PERMISSION_DENIED,
                host.permissionRequiredMessage(),
                false,
                candidates
            );
        }
        return true;
    }

    void cancelPendingPanelRequests() {
        requestGeneration.incrementAndGet();
        if (pendingPermissionRequest != null && pendingPermissionRequest.fromPanel) {
            pendingPermissionRequest = null;
        }
        if (pendingPermissionAdd != null && pendingPermissionAdd.fromPanel) {
            pendingPermissionAdd = null;
        }
    }

    void cancelStatusProbes() {
        statusProbeGeneration.incrementAndGet();
    }

    void probeAllEndpointsForStatus() {
        if (!host.isUiAlive() || probeExecutor.isShutdown()) {
            return;
        }
        long generation = statusProbeGeneration.incrementAndGet();
        List<ServerProfiles.DeviceRecord> devices = profiles.listDevices();
        for (ServerProfiles.DeviceRecord device : devices) {
            for (ServerProfiles.EndpointRecord endpoint : device.endpoints) {
                launchPassiveStatusProbe(endpoint, generation);
            }
        }
    }

    void probeSingleEndpointForStatus(String deviceId, String endpointId) {
        if (!host.isUiAlive() || probeExecutor.isShutdown()) {
            return;
        }
        ServerProfiles.DeviceRecord device = profiles.findDeviceByIdOrServerDeviceId(deviceId);
        if (device == null || device.endpoints.isEmpty()) {
            return;
        }
        ServerProfiles.EndpointRecord endpoint = (endpointId != null && !endpointId.trim().isEmpty())
            ? device.endpoint(endpointId.trim())
            : device.endpoints.get(0);
        if (endpoint == null) {
            return;
        }
        long generation = statusProbeGeneration.get();
        launchPassiveStatusProbe(endpoint, generation);
    }

    private void launchPassiveStatusProbe(ServerProfiles.EndpointRecord endpoint, long generation) {
        if (endpoint == null || host.needsLocalNetworkPermission(endpoint.origin)) {
            return;
        }
        host.runOnUiThread(() -> {
            if (host.isUiAlive() && generation == statusProbeGeneration.get()) {
                host.onEndpointOnlineStatus(endpoint.id, "checking");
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
                        host.onEndpointOnlineStatus(endpoint.id, status);
                    }
                });
            });
        } catch (RejectedExecutionException ignored) {
            // Controller shutting down.
        }
    }

    void shutdown() {
        requestGeneration.incrementAndGet();
        statusProbeGeneration.incrementAndGet();
        pendingPermissionRequest = null;
        pendingPermissionAdd = null;
        probeExecutor.shutdownNow();
    }

    private boolean canFallbackWithoutLocalNetwork(DeviceRequest request) {
        if (request.endpointId != null) {
            return false;
        }
        ServerProfiles.DeviceRecord device = profiles.getDevice(request.deviceId);
        if (device == null) {
            return false;
        }
        for (ServerProfiles.EndpointRecord endpoint : device.endpoints) {
            if (!host.needsLocalNetworkPermission(endpoint.origin)) {
                return true;
            }
        }
        return false;
    }

    private String enqueueDeviceRequest(
        String action,
        String deviceId,
        String endpointId,
        boolean connectNow,
        boolean fromPanel
    ) {
        long generation = requestGeneration.incrementAndGet();
        DeviceRequest request = new DeviceRequest(
            generation, "device-" + generation, action, deviceId, endpointId, connectNow, fromPanel, false
        );
        host.runOnUiThread(() -> {
            if (!host.isUiAlive() || generation != requestGeneration.get()) {
                return;
            }
            if (fromPanel) {
                host.setOfflinePanelPending(deviceId);
            }
            ServerProfiles.DeviceRecord device = profiles.getDevice(deviceId);
            boolean needsPermission = device != null && device.endpoints.stream()
                .filter(endpoint -> endpointId == null || endpoint.id.equals(endpointId))
                .anyMatch(endpoint -> host.needsLocalNetworkPermission(endpoint.origin));
            if (needsPermission) {
                pendingPermissionAdd = null;
                pendingPermissionRequest = request;
                host.requestLocalNetworkPermission();
            } else {
                runDeviceRequest(request);
            }
        });
        ServerProfiles.DeviceRecord device = profiles.getDevice(deviceId);
        ServerProfiles.EndpointRecord endpoint = device != null && endpointId != null
            ? device.endpoint(endpointId)
            : null;
        return "{\"ok\":true,\"pending\":true,\"requestId\":" + SimpleJson.quote(request.requestId)
            + ",\"device\":" + (device != null ? device.toJson() : "null")
            + ",\"endpoint\":" + (endpoint != null ? endpoint.toJson() : "null")
            + ",\"shellInfo\":" + host.shellInfoJson() + "}";
    }

    private void runAddProbe(PendingAdd pendingAdd) {
        if (!host.isUiAlive() || probeExecutor.isShutdown()) {
            return;
        }
        ServerProfiles.EndpointRecord probeEndpoint = pendingAdd.toProbeEndpoint();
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
        ServerProfiles.EndpointRecord probedEndpoint,
        GatewayReachabilityProbe.Result result
    ) {
        if (!host.isUiAlive() || pendingAdd.generation != requestGeneration.get()) {
            return;
        }
        List<ServerProfiles.EndpointRecord> candidates = Collections.singletonList(probedEndpoint);
        Map<String, GatewayReachabilityProbe.Result> results = Collections.singletonMap(
            probedEndpoint.id, result
        );
        if (!result.reachable) {
            String failureError = resolveDeviceFailureError(candidates, results);
            String failureMessage = resolveDeviceFailureMessage(failureError, candidates, results);
            deliverAddFailure(pendingAdd, failureError, failureMessage);
            return;
        }
        String resolvedServerDeviceId = GateUrlPolicy.isValidServerDeviceId(result.serverDeviceId)
            ? result.serverDeviceId
            : pendingAdd.serverDeviceId;
        String preferredLabel = pendingAdd.explicitLabel
            ? pendingAdd.label
            : ServerProfiles.sanitizeLabel(result.label);
        String endpointId = ServerProfiles.endpointIdOf(
            pendingAdd.mode, pendingAdd.origin, resolvedServerDeviceId
        );
        ServerProfiles.DeviceRecord existingDevice = profiles.findDeviceByEndpointId(endpointId);
        ServerProfiles.EndpointRecord existingEndpoint = existingDevice != null
            ? existingDevice.endpoint(endpointId)
            : null;
        if (existingEndpoint != null && "authorized".equals(existingEndpoint.authState)) {
            ServerProfiles.DeviceSelection updated = pendingAdd.explicitLabel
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
                String detail = buildDeviceResultDetailJson(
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
            ServerProfiles.DeviceSelection selected = profiles.selectEndpoint(
                updated.device.id, updated.endpoint.id
            );
            if (!pendingAdd.fromPanel
                && !selected.originChanged
                && !host.hasFailedPage()
                && host.isNetworkReady()) {
                String detail = buildDeviceResultDetailJson(
                    pendingAdd.requestId,
                    "add",
                    true,
                    true,
                    true,
                    null,
                    null,
                    selected.device,
                    selected.endpoint,
                    host.shellInfoJson()
                );
                host.dispatchActionResult(detail);
                return;
            }
            host.applyActivation(selected);
            return;
        }

        ProvisionalEndpoint provisional = new ProvisionalEndpoint(
            pendingAdd.mode,
            pendingAdd.origin,
            resolvedServerDeviceId,
            preferredLabel,
            pendingAdd.explicitLabel,
            pendingAdd.connectNow
        );
        if (!pendingAdd.fromPanel
            && "gate".equals(pendingAdd.mode)
            && pendingAdd.origin.equals(profiles.activeOrigin())
            && !host.hasFailedPage()) {
            host.recordProvisionalPending(provisional);
            ServerProfiles.EndpointRecord ephemeralEndpoint = provisional.toEphemeralEndpoint(result.authState);
            ServerProfiles.DeviceRecord ephemeralDevice = provisional.toEphemeralDevice(ephemeralEndpoint);
            String detail = buildDeviceResultDetailJson(
                pendingAdd.requestId,
                "add",
                true,
                true,
                true,
                null,
                null,
                ephemeralDevice,
                ephemeralEndpoint,
                host.shellInfoJson()
            );
            host.dispatchActionResult(detail);
            return;
        }
        host.applyProvisionalActivation(provisional);
    }

    private void deliverAddFailure(PendingAdd pendingAdd, String error, String message) {
        if (!host.isUiAlive() || pendingAdd.generation != requestGeneration.get()) {
            return;
        }
        String detail = buildDeviceResultDetailJson(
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

    private void runDeviceRequest(DeviceRequest request) {
        if (!host.isUiAlive() || probeExecutor.isShutdown()) {
            return;
        }
        try {
            probeExecutor.execute(() -> executeProbePlan(request));
        } catch (RejectedExecutionException ignored) {
            // Controller shutting down.
        }
    }

    private void executeProbePlan(DeviceRequest request) {
        if (!host.isUiAlive() || request.generation != requestGeneration.get()) {
            return;
        }
        ServerProfiles.DeviceRecord device = profiles.getDevice(request.deviceId);
        if (device == null) {
            host.runOnUiThread(() -> deliverDeviceFailure(
                request, "not_found", "Device not found", false, Collections.emptyList()
            ));
            return;
        }
        List<ServerProfiles.EndpointRecord> candidates = new ArrayList<>();
        for (ServerProfiles.EndpointRecord endpoint : device.endpoints) {
            if (request.endpointId == null || endpoint.id.equals(request.endpointId)) {
                candidates.add(endpoint);
            }
        }
        if (candidates.isEmpty()) {
            host.runOnUiThread(() -> deliverDeviceFailure(
                request, "not_found", "Device not found", false, Collections.emptyList()
            ));
            return;
        }

        List<CompletableFuture<GatewayReachabilityProbe.Result>> futures = launchProbes(request, candidates);
        try {
            CompletableFuture.allOf(futures.toArray(new CompletableFuture<?>[0]))
                .get(PROBE_BARRIER_TIMEOUT_SECONDS, TimeUnit.SECONDS);
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
        } catch (TimeoutException | ExecutionException | RuntimeException ignored) {
            // Any unfinished or failing probes are treated as unreachable below.
        }

        Map<String, GatewayReachabilityProbe.Result> results = collectResults(candidates, futures);
        ServerProfiles.EndpointRecord chosen = chooseEndpoint(candidates, results);
        host.runOnUiThread(() -> finishDeviceRequest(request, candidates, results, chosen));
    }

    private List<CompletableFuture<GatewayReachabilityProbe.Result>> launchProbes(
        DeviceRequest request,
        List<ServerProfiles.EndpointRecord> candidates
    ) {
        List<CompletableFuture<GatewayReachabilityProbe.Result>> futures = new ArrayList<>();
        for (ServerProfiles.EndpointRecord endpoint : candidates) {
            if (request.skipLocalNetwork && host.needsLocalNetworkPermission(endpoint.origin)) {
                futures.add(CompletableFuture.completedFuture(
                    GatewayReachabilityProbe.Result.accessFailure(
                        GatewayReachabilityProbe.ERROR_PERMISSION_DENIED,
                        0,
                        "Local network permission denied",
                        false
                    )
                ));
                continue;
            }
            try {
                futures.add(CompletableFuture.supplyAsync(
                    () -> probeRunner.probe(endpoint), probeExecutor
                ));
            } catch (RejectedExecutionException rejected) {
                futures.add(CompletableFuture.completedFuture(
                    GatewayReachabilityProbe.Result.accessFailure(
                        GatewayReachabilityProbe.ERROR_UNREACHABLE,
                        0,
                        "Probe cancelled",
                        false
                    )
                ));
            }
        }
        return futures;
    }

    private Map<String, GatewayReachabilityProbe.Result> collectResults(
        List<ServerProfiles.EndpointRecord> candidates,
        List<CompletableFuture<GatewayReachabilityProbe.Result>> futures
    ) {
        Map<String, GatewayReachabilityProbe.Result> results = new LinkedHashMap<>();
        for (int index = 0; index < candidates.size(); index++) {
            ServerProfiles.EndpointRecord endpoint = candidates.get(index);
            GatewayReachabilityProbe.Result result;
            try {
                result = futures.get(index).getNow(
                    GatewayReachabilityProbe.Result.accessFailure(
                        GatewayReachabilityProbe.ERROR_TIMEOUT,
                        0,
                        "Probe timeout",
                        false
                    )
                );
            } catch (RuntimeException error) {
                result = GatewayReachabilityProbe.Result.accessFailure(
                    GatewayReachabilityProbe.ERROR_UNREACHABLE,
                    0,
                    error.getMessage(),
                    false
                );
            }
            results.put(endpoint.id, result);
            if (result.reachable) {
                profiles.syncEndpointState(
                    endpoint.mode, endpoint.origin, result.serverDeviceId, result.label, null
                );
            }
        }
        return results;
    }

    private void finishDeviceRequest(
        DeviceRequest request,
        List<ServerProfiles.EndpointRecord> candidates,
        Map<String, GatewayReachabilityProbe.Result> results,
        ServerProfiles.EndpointRecord chosen
    ) {
        if (!host.isUiAlive() || request.generation != requestGeneration.get()) {
            return;
        }
        for (ServerProfiles.EndpointRecord candidate : candidates) {
            GatewayReachabilityProbe.Result candidateResult = results.get(candidate.id);
            if (candidateResult != null) {
                host.onEndpointOnlineStatus(candidate.id, candidateResult.reachable ? "online" : "offline");
            }
        }
        ServerProfiles.DeviceRecord current = chosen != null
            ? profiles.findDeviceByEndpointId(chosen.id)
            : profiles.getDevice(request.deviceId);
        if (current == null && !candidates.isEmpty()) {
            current = profiles.findDeviceByEndpointId(candidates.get(0).id);
        }
        if (chosen == null || current == null) {
            String failureError = resolveDeviceFailureError(candidates, results);
            String failureMessage = resolveDeviceFailureMessage(failureError, candidates, results);
            deliverDeviceFailure(request, failureError, failureMessage, false, candidates);
            return;
        }
        ServerProfiles.EndpointRecord currentEndpoint = current.endpoint(chosen.id);
        if (currentEndpoint == null) {
            deliverDeviceFailure(
                request, "device_offline", host.deviceOfflineMessage(), false, candidates
            );
            return;
        }
        ServerProfiles.DeviceSelection selected = profiles.selectEndpoint(current.id, currentEndpoint.id);
        if ("startup".equals(request.action)
            || request.fromPanel
            || selected.originChanged
            || host.hasFailedPage()
            || !host.isNetworkReady()) {
            host.applyActivation(selected);
            return;
        }
        String detail = buildDeviceResultDetailJson(
            request.requestId,
            request.action,
            true,
            true,
            true,
            null,
            null,
            selected.device,
            selected.endpoint,
            host.shellInfoJson()
        );
        host.dispatchActionResult(detail);
    }

    private void deliverDeviceFailure(
        DeviceRequest request,
        String error,
        String message,
        boolean reachable,
        List<ServerProfiles.EndpointRecord> candidates
    ) {
        if (!host.isUiAlive()) {
            return;
        }
        ServerProfiles.DeviceRecord device = profiles.getDevice(request.deviceId);
        if (device == null && request.endpointId != null) {
            device = profiles.findDeviceByEndpointId(request.endpointId);
        }
        if (device == null && !candidates.isEmpty()) {
            device = profiles.findDeviceByEndpointId(candidates.get(0).id);
        }
        if ("startup".equals(request.action)) {
            String resolvedDeviceId = device != null ? device.id : (request.deviceId != null ? request.deviceId : "");
            String resolvedLabel = device != null ? device.label : "";
            String resolvedOrigin = "";
            ServerProfiles.EndpointRecord activeEp = profiles.activeEndpoint();
            if (device != null && activeEp != null && device.endpoint(activeEp.id) != null) {
                resolvedOrigin = activeEp.origin;
            } else if (!candidates.isEmpty()) {
                resolvedOrigin = candidates.get(0).origin;
            } else if (device != null && !device.endpoints.isEmpty()) {
                resolvedOrigin = device.endpoints.get(0).origin;
            }
            boolean permissionDenied = GatewayReachabilityProbe.ERROR_PERMISSION_DENIED.equals(error);
            host.onStartupProbeFailed(
                resolvedDeviceId,
                resolvedLabel,
                resolvedOrigin,
                error,
                message,
                permissionDenied
            );
            return;
        }
        ServerProfiles.EndpointRecord endpoint = device != null ? device.endpoint(request.endpointId) : null;
        String detail = buildDeviceResultDetailJson(
            request.requestId,
            request.action,
            false,
            reachable,
            null,
            error,
            message,
            device,
            endpoint,
            host.shellInfoJson()
        );
        host.dispatchActionResult(detail);
    }

    private String deviceResponse(
        ServerProfiles.DeviceSelection selection,
        String requestId,
        Boolean reachable,
        Boolean sameOrigin
    ) {
        return "{\"ok\":true"
            + (requestId != null ? ",\"pending\":true,\"requestId\":" + SimpleJson.quote(requestId) : "")
            + (reachable != null ? ",\"reachable\":" + reachable : "")
            + (sameOrigin != null ? ",\"sameOrigin\":" + sameOrigin : "")
            + ",\"device\":" + selection.device.toJson()
            + ",\"endpoint\":" + selection.endpoint.toJson()
            + ",\"shellInfo\":" + host.shellInfoJson() + "}";
    }

    private String resolveDeviceFailureMessage(
        String failureError,
        List<ServerProfiles.EndpointRecord> candidates,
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
            return formatProbeErrorMessage(only);
        }
        return host.deviceOfflineMessage();
    }

    private String formatProbeErrorMessage(GatewayReachabilityProbe.Result result) {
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

    static ServerProfiles.EndpointRecord chooseEndpoint(
        List<ServerProfiles.EndpointRecord> endpoints,
        Map<String, GatewayReachabilityProbe.Result> results
    ) {
        ServerProfiles.EndpointRecord best = null;
        int bestRank = 5;
        for (ServerProfiles.EndpointRecord endpoint : endpoints) {
            GatewayReachabilityProbe.Result result = results.get(endpoint.id);
            String effectiveAuth = "authorized".equals(endpoint.authState)
                ? endpoint.authState
                : (result != null && !"unknown".equals(result.authState) ? result.authState : endpoint.authState);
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

    static String resolveDeviceFailureError(
        List<ServerProfiles.EndpointRecord> candidates,
        Map<String, GatewayReachabilityProbe.Result> results
    ) {
        boolean allPermissionDenied = !candidates.isEmpty();
        for (ServerProfiles.EndpointRecord endpoint : candidates) {
            GatewayReachabilityProbe.Result result = results.get(endpoint.id);
            if (result == null || !GatewayReachabilityProbe.ERROR_PERMISSION_DENIED.equals(result.errorCode)) {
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

    static String buildDeviceResultDetailJson(
        String requestId,
        String action,
        boolean ok,
        Boolean reachable,
        Boolean sameOrigin,
        String error,
        String message,
        ServerProfiles.DeviceRecord device,
        ServerProfiles.EndpointRecord endpoint,
        String shellInfo
    ) {
        return "{\"requestId\":" + SimpleJson.quote(requestId)
            + ",\"action\":" + SimpleJson.quote(action)
            + ",\"ok\":" + ok
            + ",\"reachable\":" + (reachable == null ? "null" : reachable)
            + ",\"sameOrigin\":" + (sameOrigin == null ? "null" : sameOrigin)
            + ",\"error\":" + SimpleJson.quote(error)
            + ",\"message\":" + SimpleJson.quote(message)
            + ",\"device\":" + (device != null ? device.toJson() : "null")
            + ",\"endpoint\":" + (endpoint != null ? endpoint.toJson() : "null")
            + ",\"shellInfo\":" + (shellInfo != null ? shellInfo : "null") + "}";
    }

    static String errorJson(String code) {
        return "{\"ok\":false,\"error\":" + SimpleJson.quote(code) + "}";
    }
}
