import { AGENT_RUNTIMES } from "@/services/runtimeRegistry";

export type SettingsGroupId = "general" | "connection" | "agents";

export interface ResolvedSettingsHash {
  group: SettingsGroupId;
  sectionId: string;
  elementId: string;
}

const GENERAL_MAP: Record<string, { sectionId: string; elementId: string }> = {
  "#settings-system": { sectionId: "appearance", elementId: "settings-general" },
  "#settings-general": { sectionId: "appearance", elementId: "settings-general" },
  "#settings-appearance": { sectionId: "appearance", elementId: "settings-appearance" },
  "#settings-language": { sectionId: "language", elementId: "settings-language" },
  "#settings-user-name": { sectionId: "user-name", elementId: "settings-user-name" },
};

const CONNECTION_MAP: Record<string, { sectionId: string; elementId: string; localOnly: boolean }> =
  {
    "#settings-connection": {
      sectionId: "remote-access",
      elementId: "settings-connection",
      localOnly: false,
    },
    "#settings-remote-auth": {
      sectionId: "remote-auth",
      elementId: "settings-remote-auth",
      localOnly: true,
    },
    "#settings-remote-pending": {
      sectionId: "remote-auth",
      elementId: "settings-remote-auth",
      localOnly: true,
    },
    "#settings-remote-devices": {
      sectionId: "remote-auth",
      elementId: "settings-remote-devices",
      localOnly: true,
    },
    "#settings-remote-access": {
      sectionId: "remote-access",
      elementId: "settings-remote-access",
      localOnly: true,
    },
    "#settings-remote-lan": {
      sectionId: "remote-access",
      elementId: "settings-remote-lan",
      localOnly: true,
    },
    "#settings-remote-gate": {
      sectionId: "remote-access",
      elementId: "settings-remote-gate",
      localOnly: true,
    },
    "#settings-remote-gate-origin": {
      sectionId: "remote-gate-origin",
      elementId: "settings-remote-gate-origin",
      localOnly: false,
    },
    "#settings-remote-hosts": {
      sectionId: "remote-hosts",
      elementId: "settings-remote-hosts",
      localOnly: false,
    },
  };

export function resolveSettingsHash(
  hash: string,
  localAccessAvailable: boolean,
): ResolvedSettingsHash | null {
  if (!hash) {
    return null;
  }
  const general = GENERAL_MAP[hash];
  if (general) {
    return { group: "general", ...general };
  }
  const connection = CONNECTION_MAP[hash];
  if (connection) {
    if (!localAccessAvailable && (connection.localOnly || hash === "#settings-connection")) {
      return {
        group: "connection",
        sectionId: "remote-hosts",
        elementId: "settings-remote-hosts",
      };
    }
    return {
      group: "connection",
      sectionId: connection.sectionId,
      elementId: connection.elementId,
    };
  }
  if (hash === "#settings-agents") {
    return {
      group: "agents",
      sectionId: AGENT_RUNTIMES[0].id,
      elementId: "settings-agents",
    };
  }
  const runtime = AGENT_RUNTIMES.find(({ id }) => hash === `#settings-${id}`);
  if (runtime) {
    return {
      group: "agents",
      sectionId: runtime.id,
      elementId: `settings-${runtime.id}`,
    };
  }
  return null;
}
