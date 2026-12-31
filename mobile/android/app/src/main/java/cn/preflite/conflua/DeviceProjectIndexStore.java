package cn.preflite.conflua;

import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

final class DeviceProjectIndexStore {

    static final String KEY_DEVICE_PROJECTS = "device_projects_v1";
    static final int MAX_PROJECTS_PER_DEVICE = 128;
    static final int MAX_NAME_LENGTH = 80;
    static final int MAX_WORKSPACE_PATH_LENGTH = 500;
    static final int MAX_REPOSITORY_KEY_LENGTH = DeviceTargetRoutePolicy.MAX_REPOSITORY_KEY_LENGTH;

    static final class ProjectRecord {
        final String id;
        final String name;
        final String workspacePath;
        final String repositoryKey;

        ProjectRecord(String id, String name, String workspacePath, String repositoryKey) {
            this.id = id;
            this.name = name;
            this.workspacePath = workspacePath;
            this.repositoryKey = repositoryKey;
        }

        String toJson() {
            return "{\"id\":" + SimpleJson.quote(id)
                + ",\"name\":" + SimpleJson.quote(name)
                + ",\"workspacePath\":" + SimpleJson.quote(workspacePath)
                + ",\"repositoryKey\":" + SimpleJson.quote(repositoryKey) + "}";
        }
    }

    private final Map<String, List<ProjectRecord>> projectsByDevice = new LinkedHashMap<>();

    DeviceProjectIndexStore(ServerProfiles.Store store) {
        String raw = store.getString(KEY_DEVICE_PROJECTS, null);
        if (raw == null || raw.trim().isEmpty()) {
            return;
        }
        Map<String, Object> parsed = SimpleJson.parseObject(raw);
        if (parsed == null) {
            return;
        }
        for (Map.Entry<String, Object> entry : parsed.entrySet()) {
            String deviceId = DeviceRecords.sanitizeText(entry.getKey(), 128);
            if (deviceId.isEmpty() || !(entry.getValue() instanceof List<?> rawList)) {
                continue;
            }
            List<ProjectRecord> sanitized = sanitizeProjectList(rawList);
            if (!sanitized.isEmpty()) {
                projectsByDevice.put(deviceId, sanitized);
            }
        }
    }

    static List<ProjectRecord> parseProjectsJson(String projectsJson) {
        List<Object> rawList = SimpleJson.parseArray(projectsJson);
        if (rawList == null) {
            return null;
        }
        return sanitizeProjectList(rawList);
    }

    static List<ProjectRecord> sanitizeProjectList(List<?> rawList) {
        if (rawList == null || rawList.isEmpty()) {
            return Collections.emptyList();
        }
        Map<String, ProjectRecord> dedup = new LinkedHashMap<>();
        for (Object item : rawList) {
            if (dedup.size() >= MAX_PROJECTS_PER_DEVICE) {
                break;
            }
            if (!(item instanceof Map<?, ?> fields)) {
                continue;
            }
            String id = DeviceRecords.sanitizeText(
                DeviceRecords.asString(fields.get("id")),
                DeviceTargetRoutePolicy.MAX_ROOM_ID_LENGTH
            );
            if (!DeviceTargetRoutePolicy.isValidRoomId(id)) {
                continue;
            }
            String repositoryKey = sanitizeRepositoryKey(
                DeviceRecords.asString(fields.get("repositoryKey"))
            );
            if (repositoryKey.isEmpty()) {
                continue;
            }
            String name = DeviceRecords.sanitizeText(
                DeviceRecords.asString(fields.get("name")),
                MAX_NAME_LENGTH
            );
            String workspacePath = DeviceRecords.sanitizeText(
                DeviceRecords.asString(fields.get("workspacePath")),
                MAX_WORKSPACE_PATH_LENGTH
            );
            dedup.put(id, new ProjectRecord(id, name, workspacePath, repositoryKey));
        }
        return new ArrayList<>(dedup.values());
    }

    static String sanitizeRepositoryKey(String raw) {
        String cleaned = DeviceRecords.sanitizeText(raw, MAX_REPOSITORY_KEY_LENGTH);
        return DeviceTargetRoutePolicy.isValidRepositoryKey(cleaned) ? cleaned : "";
    }

    List<ProjectRecord> getDeviceProjects(String deviceId) {
        if (deviceId == null || deviceId.isEmpty()) {
            return Collections.emptyList();
        }
        List<ProjectRecord> stored = projectsByDevice.get(deviceId);
        return stored == null ? Collections.emptyList() : new ArrayList<>(stored);
    }

    void replaceDeviceProjects(String deviceId, List<ProjectRecord> projects) {
        if (deviceId == null || deviceId.isEmpty()) {
            return;
        }
        if (projects == null || projects.isEmpty()) {
            projectsByDevice.remove(deviceId);
            return;
        }
        List<ProjectRecord> bounded = projects.size() > MAX_PROJECTS_PER_DEVICE
            ? new ArrayList<>(projects.subList(0, MAX_PROJECTS_PER_DEVICE))
            : new ArrayList<>(projects);
        projectsByDevice.put(deviceId, bounded);
    }

    void mergeDevices(String targetDeviceId, String sourceDeviceId) {
        if (targetDeviceId == null
            || targetDeviceId.isEmpty()
            || sourceDeviceId == null
            || sourceDeviceId.isEmpty()
            || targetDeviceId.equals(sourceDeviceId)) {
            return;
        }
        List<ProjectRecord> source = projectsByDevice.remove(sourceDeviceId);
        if (source == null || source.isEmpty()) {
            return;
        }
        List<ProjectRecord> target = projectsByDevice.get(targetDeviceId);
        Map<String, ProjectRecord> merged = new LinkedHashMap<>();
        if (target != null) {
            for (ProjectRecord project : target) {
                if (merged.size() >= MAX_PROJECTS_PER_DEVICE) {
                    break;
                }
                merged.put(project.id, project);
            }
        }
        for (ProjectRecord project : source) {
            if (merged.size() >= MAX_PROJECTS_PER_DEVICE) {
                break;
            }
            merged.putIfAbsent(project.id, project);
        }
        if (!merged.isEmpty()) {
            projectsByDevice.put(targetDeviceId, new ArrayList<>(merged.values()));
        }
    }

    void removeDevice(String deviceId) {
        if (deviceId != null && !deviceId.isEmpty()) {
            projectsByDevice.remove(deviceId);
        }
    }

    boolean retainDevices(Set<String> validDeviceIds) {
        if (validDeviceIds == null) {
            boolean hadEntries = !projectsByDevice.isEmpty();
            projectsByDevice.clear();
            return hadEntries;
        }
        return projectsByDevice.keySet().retainAll(validDeviceIds);
    }

    void writeTo(Map<String, String> values) {
        values.put(KEY_DEVICE_PROJECTS, toStorageJson());
    }

    String toStorageJson() {
        StringBuilder json = new StringBuilder("{");
        boolean first = true;
        for (Map.Entry<String, List<ProjectRecord>> entry : projectsByDevice.entrySet()) {
            List<ProjectRecord> projects = entry.getValue();
            if (projects == null || projects.isEmpty()) {
                continue;
            }
            if (!first) {
                json.append(',');
            }
            first = false;
            json.append(SimpleJson.quote(entry.getKey()))
                .append(':')
                .append(projectsToJson(projects));
        }
        return json.append('}').toString();
    }

    static String projectsToJson(List<ProjectRecord> projects) {
        StringBuilder json = new StringBuilder("[");
        if (projects != null) {
            for (int index = 0; index < projects.size(); index++) {
                if (index > 0) {
                    json.append(',');
                }
                json.append(projects.get(index).toJson());
            }
        }
        return json.append(']').toString();
    }
}
