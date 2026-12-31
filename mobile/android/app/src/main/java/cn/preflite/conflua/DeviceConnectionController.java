package cn.preflite.conflua;

import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicLong;

final class DeviceConnectionController {

    private static final long PROBE_BARRIER_TIMEOUT_SECONDS = 10L;
    static final long GATE_GRACE_FOR_LAN_MS = 400L;

    interface ProbeRunner {
        GatewayReachabilityProbe.Result probe(DeviceRecords.EndpointRecord endpoint);
    }

    interface Host {
        boolean isUiAlive();

        boolean needsLocalNetworkPermission(String origin);

        void requestLocalNetworkPermission();

        void runOnUiThread(Runnable task);

        void refreshOfflineProfiles();

        void setOfflinePanelPending(String deviceId);

        void applyActivation(DeviceRecords.DeviceSelection selection);

        void applyProvisionalActivation(ProvisionalEndpoint provisional);

        void dispatchActionResult(String detailJson);

        default void dispatchProjectSwitchResult(String detailJson) {}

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
            return DeviceRecords.endpointIdOf(mode, origin, serverDeviceId);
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
        final String targetEntryPath;

        DeviceRequest(
            long generation,
            String requestId,
            String action,
            String deviceId,
            String endpointId,
            boolean connectNow,
            boolean fromPanel,
            boolean skipLocalNetwork,
            String targetEntryPath
        ) {
            this.generation = generation;
            this.requestId = requestId;
            this.action = action;
            this.deviceId = deviceId;
            this.endpointId = endpointId;
            this.connectNow = connectNow;
            this.fromPanel = fromPanel;
            this.skipLocalNetwork = skipLocalNetwork;
            this.targetEntryPath = targetEntryPath;
        }

        DeviceRequest withoutLocalNetwork() {
            return new DeviceRequest(
                generation,
                requestId,
                action,
                deviceId,
                endpointId,
                connectNow,
                fromPanel,
                true,
                targetEntryPath
            );
        }
    }

    private final ServerProfiles profiles;
    private final Host host;
    private final ProbeRunner probeRunner;
    private final ExecutorService probeExecutor;
    private final long gateGraceForLanMs;
    private final AtomicLong requestGeneration = new AtomicLong(0);
    private final DeviceAddCoordinator addCoordinator;
    private final EndpointStatusMonitor statusMonitor;
    private DeviceRequest pendingPermissionRequest;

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
        this(profiles, host, probeRunner, probeExecutor, GATE_GRACE_FOR_LAN_MS);
    }

    DeviceConnectionController(
        ServerProfiles profiles,
        Host host,
        ProbeRunner probeRunner,
        ExecutorService probeExecutor,
        long gateGraceForLanMs
    ) {
        this.profiles = profiles;
        this.host = host;
        this.probeRunner = probeRunner;
        this.probeExecutor = probeExecutor;
        this.gateGraceForLanMs = Math.max(0L, gateGraceForLanMs);
        this.addCoordinator = new DeviceAddCoordinator(
            profiles, host, probeRunner, probeExecutor, requestGeneration
        );
        this.statusMonitor = new EndpointStatusMonitor(
            profiles, host, probeRunner, probeExecutor
        );
    }

    String addDeviceAddress(String rawAddress, String label, boolean connectNow) {
        return addCoordinator.addDeviceAddress(
            rawAddress,
            label,
            connectNow,
            () -> pendingPermissionRequest = null
        );
    }

    String connectDevice(String deviceId, String endpointId) {
        DeviceRecords.DeviceRecord device = profiles.getDevice(deviceId);
        if (device == null || (endpointId != null && device.endpoint(endpointId) == null)) {
            return errorJson("not_found");
        }
        if (endpointId == null && device.endpoints.size() == 1) {
            endpointId = device.endpoints.get(0).id;
        }
        return enqueueDeviceRequest("connect", deviceId, endpointId, true, true, null);
    }

    String connectDeviceProject(String deviceId, String roomId, String repositoryKey) {
        String trimmedDeviceId = deviceId == null ? "" : deviceId.trim();
        DeviceRecords.DeviceRecord device = trimmedDeviceId.isEmpty()
            ? null
            : profiles.getDevice(trimmedDeviceId);
        if (device == null || device.endpoints.isEmpty()) {
            return errorJson("not_found");
        }
        if (!DeviceTargetRoutePolicy.isValidRoomId(roomId)) {
            return errorJson("invalid_room_id");
        }
        if (!DeviceTargetRoutePolicy.isValidRepositoryKey(repositoryKey)) {
            return errorJson("invalid_repository_key");
        }
        String targetPath = DeviceTargetRoutePolicy.buildSafeProjectPath(roomId, repositoryKey);
        if (targetPath == null) {
            return errorJson("invalid_target_route");
        }
        return enqueueDeviceRequest("connect_project", device.id, null, true, false, targetPath);
    }

    String connectDeviceTarget(String deviceId, String rawTargetEntryPath) {
        String trimmedDeviceId = deviceId == null ? "" : deviceId.trim();
        DeviceRecords.DeviceRecord device = trimmedDeviceId.isEmpty()
            ? profiles.activeDevice()
            : profiles.findDeviceByIdOrServerDeviceId(trimmedDeviceId);
        if (device == null || device.endpoints.isEmpty()) {
            return errorJson("not_found");
        }
        String safePath = DeviceTargetRoutePolicy.sanitizeTargetEntryPath(rawTargetEntryPath);
        if (safePath == null) {
            return errorJson("invalid_target_route");
        }
        return enqueueDeviceRequest("connect_target", device.id, null, true, false, safePath);
    }

    String connectDeviceForStartup(String deviceId) {
        return connectDeviceForStartup(deviceId, null);
    }

    String connectDeviceForStartup(String deviceId, String rawTargetEntryPath) {
        DeviceRecords.DeviceRecord device = profiles.getDevice(deviceId);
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
        String safeTargetPath = DeviceTargetRoutePolicy.sanitizeTargetEntryPath(rawTargetEntryPath);
        return enqueueDeviceRequest("startup", deviceId, null, true, false, safeTargetPath);
    }

    boolean onLocalNetworkPermissionResult(boolean granted) {
        if (addCoordinator.onLocalNetworkPermissionResult(granted)) {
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
        } else if (EndpointRouteSelector.canFallbackWithoutLocalNetwork(profiles, host, request)) {
            runDeviceRequest(request.withoutLocalNetwork());
        } else {
            DeviceRecords.DeviceRecord device = profiles.getDevice(request.deviceId);
            List<DeviceRecords.EndpointRecord> candidates =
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
        addCoordinator.clearPendingPermission();
    }

    void cancelStatusProbes() {
        statusMonitor.cancel();
    }

    void probeAllEndpointsForStatus() {
        statusMonitor.probeAllEndpoints();
    }

    void probeSingleEndpointForStatus(String deviceId, String endpointId) {
        statusMonitor.probeSingleEndpoint(deviceId, endpointId);
    }

    static String aggregateDeviceLiveStatus(
        DeviceRecords.DeviceRecord device,
        Map<String, String> endpointStatuses
    ) {
        if (device == null
            || device.endpoints.isEmpty()
            || endpointStatuses == null
            || endpointStatuses.isEmpty()) {
            return "unknown";
        }
        boolean hasChecking = false;
        int offlineCount = 0;
        for (DeviceRecords.EndpointRecord endpoint : device.endpoints) {
            String status = endpointStatuses.get(endpoint.id);
            if ("online".equals(status)) {
                return "online";
            }
            if ("checking".equals(status)) {
                hasChecking = true;
            } else if ("offline".equals(status)) {
                offlineCount++;
            }
        }
        if (hasChecking) {
            return "checking";
        }
        return offlineCount == device.endpoints.size() ? "offline" : "unknown";
    }

    Map<String, String> snapshotDeviceLiveStatuses() {
        Map<String, String> endpointStatuses = statusMonitor.snapshotStatuses();
        Map<String, String> aggregated = new LinkedHashMap<>();
        for (DeviceRecords.DeviceRecord device : profiles.listDevices()) {
            aggregated.put(device.id, aggregateDeviceLiveStatus(device, endpointStatuses));
        }
        return aggregated;
    }

    void shutdown() {
        requestGeneration.incrementAndGet();
        statusMonitor.cancel();
        pendingPermissionRequest = null;
        addCoordinator.clearPendingPermission();
        probeExecutor.shutdownNow();
    }

    private String enqueueDeviceRequest(
        String action,
        String deviceId,
        String endpointId,
        boolean connectNow,
        boolean fromPanel,
        String targetEntryPath
    ) {
        long generation = requestGeneration.incrementAndGet();
        DeviceRequest request = new DeviceRequest(
            generation,
            "device-" + generation,
            action,
            deviceId,
            endpointId,
            connectNow,
            fromPanel,
            false,
            targetEntryPath
        );
        host.runOnUiThread(() -> {
            if (!host.isUiAlive() || generation != requestGeneration.get()) {
                return;
            }
            if (fromPanel) {
                host.setOfflinePanelPending(deviceId);
            }
            DeviceRecords.DeviceRecord device = profiles.getDevice(deviceId);
            boolean needsPermission = device != null && device.endpoints.stream()
                .filter(endpoint -> endpointId == null || endpoint.id.equals(endpointId))
                .anyMatch(endpoint -> host.needsLocalNetworkPermission(endpoint.origin));
            if (needsPermission) {
                addCoordinator.clearPendingPermission();
                pendingPermissionRequest = request;
                host.requestLocalNetworkPermission();
            } else {
                runDeviceRequest(request);
            }
        });
        if ("connect_project".equals(action)) {
            return "{\"ok\":true,\"pending\":true,\"requestId\":"
                + SimpleJson.quote(request.requestId) + "}";
        }
        DeviceRecords.DeviceRecord device = profiles.getDevice(deviceId);
        DeviceRecords.EndpointRecord endpoint = device != null && endpointId != null
            ? device.endpoint(endpointId)
            : null;
        return "{\"ok\":true,\"pending\":true,\"requestId\":" + SimpleJson.quote(request.requestId)
            + ",\"device\":" + (device != null ? device.toJson() : "null")
            + ",\"endpoint\":" + (endpoint != null ? endpoint.toJson() : "null")
            + ",\"shellInfo\":" + host.shellInfoJson() + "}";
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
        DeviceRecords.DeviceRecord device = profiles.getDevice(request.deviceId);
        if (device == null) {
            host.runOnUiThread(() -> deliverDeviceFailure(
                request, "not_found", "Device not found", false, Collections.emptyList()
            ));
            return;
        }
        List<DeviceRecords.EndpointRecord> candidates = new ArrayList<>();
        for (DeviceRecords.EndpointRecord endpoint : device.endpoints) {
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
        Map<String, GatewayReachabilityProbe.Result> completedResults = raceProbes(
            request, candidates, futures
        );
        for (CompletableFuture<GatewayReachabilityProbe.Result> future : futures) {
            if (!future.isDone()) {
                future.cancel(true);
            }
        }
        if (!host.isUiAlive() || request.generation != requestGeneration.get()) {
            return;
        }

        Map<String, GatewayReachabilityProbe.Result> results = collectResults(candidates, completedResults);
        DeviceRecords.EndpointRecord chosen = EndpointRouteSelector.chooseEndpoint(candidates, results);
        if (chosen == null) {
            for (DeviceRecords.EndpointRecord endpoint : candidates) {
                if (!results.containsKey(endpoint.id)) {
                    results.put(
                        endpoint.id,
                        GatewayReachabilityProbe.Result.accessFailure(
                            GatewayReachabilityProbe.ERROR_TIMEOUT,
                            0,
                            "Probe timeout",
                            false
                        )
                    );
                }
            }
        }
        host.runOnUiThread(() -> finishDeviceRequest(request, candidates, results, chosen));
    }

    private Map<String, GatewayReachabilityProbe.Result> raceProbes(
        DeviceRequest request,
        List<DeviceRecords.EndpointRecord> candidates,
        List<CompletableFuture<GatewayReachabilityProbe.Result>> futures
    ) {
        final Object monitor = new Object();
        final Map<String, GatewayReachabilityProbe.Result> completed = new LinkedHashMap<>();
        int lanCount = 0;
        for (DeviceRecords.EndpointRecord endpoint : candidates) {
            if ("lan".equals(endpoint.mode)) {
                lanCount++;
            }
        }
        final int[] remaining = new int[] { candidates.size(), lanCount };
        final boolean[] lanAuthorizedFound = new boolean[] { false };
        final boolean[] gateGraceArmed = new boolean[] { false };
        final long[] gateGraceDeadlineNanos = new long[] { 0L };

        for (int index = 0; index < candidates.size(); index++) {
            final DeviceRecords.EndpointRecord endpoint = candidates.get(index);
            final CompletableFuture<GatewayReachabilityProbe.Result> future = futures.get(index);
            future.whenComplete((probeResult, error) -> {
                GatewayReachabilityProbe.Result resolved;
                if (error != null || probeResult == null) {
                    Throwable cause = error != null && error.getCause() != null ? error.getCause() : error;
                    resolved = GatewayReachabilityProbe.Result.accessFailure(
                        GatewayReachabilityProbe.ERROR_UNREACHABLE,
                        0,
                        cause != null ? cause.getMessage() : "Probe failed",
                        false
                    );
                } else {
                    resolved = probeResult;
                }
                String effectiveAuth = "authorized".equals(endpoint.authState)
                    ? endpoint.authState
                    : (resolved.authState != null && !"unknown".equals(resolved.authState)
                        ? resolved.authState
                        : endpoint.authState);
                int rank = EndpointRouteSelector.endpointRouteRank(
                    endpoint.mode, resolved.reachable, effectiveAuth
                );
                synchronized (monitor) {
                    completed.put(endpoint.id, resolved);
                    remaining[0]--;
                    if ("lan".equals(endpoint.mode)) {
                        remaining[1]--;
                    }
                    if (rank == 0) {
                        lanAuthorizedFound[0] = true;
                    } else if (rank == 1 && !gateGraceArmed[0]) {
                        gateGraceArmed[0] = true;
                        gateGraceDeadlineNanos[0] =
                            System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(gateGraceForLanMs);
                    }
                    monitor.notifyAll();
                }
            });
        }

        long barrierDeadlineNanos =
            System.nanoTime() + TimeUnit.SECONDS.toNanos(PROBE_BARRIER_TIMEOUT_SECONDS);
        synchronized (monitor) {
            while (remaining[0] > 0 && !lanAuthorizedFound[0]) {
                if (!host.isUiAlive() || request.generation != requestGeneration.get()) {
                    break;
                }
                long effectiveDeadline = barrierDeadlineNanos;
                if (gateGraceArmed[0]) {
                    if (remaining[1] <= 0) {
                        break;
                    }
                    if (gateGraceDeadlineNanos[0] - effectiveDeadline < 0L) {
                        effectiveDeadline = gateGraceDeadlineNanos[0];
                    }
                }
                long remainingNanos = effectiveDeadline - System.nanoTime();
                if (remainingNanos <= 0L) {
                    break;
                }
                long waitMillis = remainingNanos / 1_000_000L;
                int waitNanos = (int) (remainingNanos % 1_000_000L);
                try {
                    monitor.wait(waitMillis, waitNanos);
                } catch (InterruptedException interrupted) {
                    Thread.currentThread().interrupt();
                    break;
                }
            }
            return new LinkedHashMap<>(completed);
        }
    }

    private List<CompletableFuture<GatewayReachabilityProbe.Result>> launchProbes(
        DeviceRequest request,
        List<DeviceRecords.EndpointRecord> candidates
    ) {
        List<CompletableFuture<GatewayReachabilityProbe.Result>> futures = new ArrayList<>();
        for (DeviceRecords.EndpointRecord endpoint : candidates) {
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
        List<DeviceRecords.EndpointRecord> candidates,
        Map<String, GatewayReachabilityProbe.Result> completedResults
    ) {
        Map<String, GatewayReachabilityProbe.Result> results = new LinkedHashMap<>();
        for (DeviceRecords.EndpointRecord endpoint : candidates) {
            GatewayReachabilityProbe.Result result = completedResults.get(endpoint.id);
            if (result == null) {
                continue;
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
        List<DeviceRecords.EndpointRecord> candidates,
        Map<String, GatewayReachabilityProbe.Result> results,
        DeviceRecords.EndpointRecord chosen
    ) {
        if (!host.isUiAlive() || request.generation != requestGeneration.get()) {
            return;
        }
        for (DeviceRecords.EndpointRecord candidate : candidates) {
            GatewayReachabilityProbe.Result candidateResult = results.get(candidate.id);
            if (candidateResult != null) {
                statusMonitor.recordAndNotifyStatus(
                    candidate.id, candidateResult.reachable ? "online" : "offline"
                );
            }
        }
        DeviceRecords.DeviceRecord current = chosen != null
            ? profiles.findDeviceByEndpointId(chosen.id)
            : profiles.getDevice(request.deviceId);
        if (current == null && !candidates.isEmpty()) {
            current = profiles.findDeviceByEndpointId(candidates.get(0).id);
        }
        if (chosen == null || current == null) {
            String failureError = EndpointRouteSelector.resolveDeviceFailureError(candidates, results);
            String failureMessage = EndpointRouteSelector.resolveDeviceFailureMessage(
                host, failureError, candidates, results
            );
            deliverDeviceFailure(request, failureError, failureMessage, false, candidates);
            return;
        }
        DeviceRecords.EndpointRecord currentEndpoint = current.endpoint(chosen.id);
        if (currentEndpoint == null) {
            deliverDeviceFailure(
                request, "device_offline", host.deviceOfflineMessage(), false, candidates
            );
            return;
        }
        DeviceRecords.DeviceSelection selected = profiles.selectEndpoint(current.id, currentEndpoint.id);
        if (selected == null) {
            deliverDeviceFailure(
                request, "device_offline", host.deviceOfflineMessage(), false, candidates
            );
            return;
        }
        if (request.targetEntryPath != null) {
            selected = selected.withTargetEntryPath(request.targetEntryPath);
        }
        host.applyActivation(selected);
    }

    private void deliverDeviceFailure(
        DeviceRequest request,
        String error,
        String message,
        boolean reachable,
        List<DeviceRecords.EndpointRecord> candidates
    ) {
        if (!host.isUiAlive()) {
            return;
        }
        DeviceRecords.DeviceRecord device = profiles.getDevice(request.deviceId);
        if (device == null && request.endpointId != null) {
            device = profiles.findDeviceByEndpointId(request.endpointId);
        }
        if (device == null && !candidates.isEmpty()) {
            device = profiles.findDeviceByEndpointId(candidates.get(0).id);
        }
        if ("startup".equals(request.action)) {
            String resolvedDeviceId = device != null
                ? device.id
                : (request.deviceId != null ? request.deviceId : "");
            String resolvedLabel = device != null ? device.label : "";
            String resolvedOrigin = EndpointRouteSelector.resolveStartupFailureOrigin(
                profiles, device, candidates
            );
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
        if ("connect_project".equals(request.action)) {
            String resolvedDeviceId = device != null
                ? device.id
                : (request.deviceId != null ? request.deviceId : "");
            String detail = buildProjectSwitchResultDetailJson(
                request.requestId,
                false,
                resolvedDeviceId,
                error,
                message
            );
            host.dispatchProjectSwitchResult(detail);
            return;
        }
        DeviceRecords.EndpointRecord endpoint = device != null ? device.endpoint(request.endpointId) : null;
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

    static int endpointRouteRank(String mode, boolean reachable, String authState) {
        return EndpointRouteSelector.endpointRouteRank(mode, reachable, authState);
    }

    static DeviceRecords.EndpointRecord chooseEndpoint(
        List<DeviceRecords.EndpointRecord> endpoints,
        Map<String, GatewayReachabilityProbe.Result> results
    ) {
        return EndpointRouteSelector.chooseEndpoint(endpoints, results);
    }

    static String resolveDeviceFailureError(
        List<DeviceRecords.EndpointRecord> candidates,
        Map<String, GatewayReachabilityProbe.Result> results
    ) {
        return EndpointRouteSelector.resolveDeviceFailureError(candidates, results);
    }

    static String buildDeviceResultDetailJson(
        String requestId,
        String action,
        boolean ok,
        Boolean reachable,
        Boolean sameOrigin,
        String error,
        String message,
        DeviceRecords.DeviceRecord device,
        DeviceRecords.EndpointRecord endpoint,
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

    static String buildProjectSwitchResultDetailJson(
        String requestId,
        boolean ok,
        String deviceId,
        String error,
        String message
    ) {
        return "{\"requestId\":" + SimpleJson.quote(requestId)
            + ",\"ok\":" + ok
            + ",\"deviceId\":" + SimpleJson.quote(deviceId)
            + ",\"error\":" + SimpleJson.quote(error)
            + ",\"message\":" + SimpleJson.quote(message) + "}";
    }

    static String errorJson(String code) {
        return "{\"ok\":false,\"error\":" + SimpleJson.quote(code) + "}";
    }
}
