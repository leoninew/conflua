import type AppIcon from "@/components/AppIcon.vue";
import type { AgentSetupItem } from "@/services/agentSetupApi";
import type { AgentRuntime } from "@/services/roomApi";
import { AGENT_RUNTIMES, isAgentRuntime } from "@/services/runtimeRegistry";

export type SettingsGroupId = "general" | "shortcuts" | "connection" | "agents";
export type SettingsNavIcon = InstanceType<typeof AppIcon>["$props"]["name"];

export interface SettingsNavItem {
  id: string;
  label: string;
  icon?: SettingsNavIcon;
  badge?: string | number;
  hint?: string;
}

export interface SettingsNavGroup {
  id: SettingsGroupId;
  label: string;
  hideTitle?: boolean;
  items: SettingsNavItem[];
}

export interface SettingsCardVisibility {
  showRemoteHostsCard: boolean;
  hasConnectionGroup: boolean;
  showShortcutsCard: boolean;
  showDesktopShellCard: boolean;
  showExternalEditorCard: boolean;
}

export interface ResolvedSettingsHash {
  group: SettingsGroupId;
  sectionId: string;
  elementId: string;
}

export function resolveActiveAgentRuntime(candidate: string | undefined): AgentRuntime {
  return candidate && isAgentRuntime(candidate) ? candidate : AGENT_RUNTIMES[0].id;
}

export function resolveAgentNavHint(item: AgentSetupItem | undefined): string | undefined {
  if (!item) {
    return undefined;
  }
  if (item.installJob?.status === "running") {
    return "settings.agentSetup.navHintInstalling";
  }
  if (item.status === "missing") {
    return "settings.agentSetup.navHintMissing";
  }
  if (item.status === "invalid_path") {
    return "settings.agentSetup.navHintInvalidPath";
  }
  return undefined;
}

export function resolveSettingsCardVisibility(input: {
  mobile: boolean;
  androidShell: boolean;
  desktopShell: boolean;
  canOpenLocalDesktopWorkspace: boolean;
  remoteAccessAvailable: boolean;
  peerSwitcherAvailable: boolean;
}): SettingsCardVisibility {
  const showRemoteHostsCard = input.peerSwitcherAvailable;
  return {
    showRemoteHostsCard,
    hasConnectionGroup: input.remoteAccessAvailable || showRemoteHostsCard,
    showShortcutsCard: !input.mobile && !input.androidShell,
    showDesktopShellCard: input.desktopShell && !input.mobile,
    showExternalEditorCard: input.canOpenLocalDesktopWorkspace && !input.mobile,
  };
}

export function buildSettingsNavGroups(input: {
  showDesktopShellCard: boolean;
  showExternalEditorCard: boolean;
  showShortcutsCard: boolean;
  remoteAccessAvailable: boolean;
  showRemoteHostsCard: boolean;
  pendingCount: number;
  agentItems: Partial<Record<AgentRuntime, AgentSetupItem>>;
}): SettingsNavGroup[] {
  const hasConnectionGroup = input.remoteAccessAvailable || input.showRemoteHostsCard;
  return [
    {
      id: "general",
      label: "settings.tabGeneral",
      items: [
        { id: "appearance", label: "settings.appearanceTitle", icon: "palette" },
        { id: "language", label: "settings.language", icon: "language" },
        { id: "auto-read", label: "settings.autoReadTitle", icon: "volume" },
        { id: "alerts", label: "alerts.navLabel", icon: "bell" },
        { id: "user-name", label: "settings.userName", icon: "user" },
        ...(input.showDesktopShellCard
          ? [{ id: "desktop-shell", label: "desktopShell.navLabel", icon: "monitor" as const }]
          : []),
        ...(input.showExternalEditorCard
          ? [{ id: "external-editor", label: "externalEditor.navLabel", icon: "wrench" as const }]
          : []),
        { id: "about", label: "appMenu.about", icon: "info" },
      ],
    },
    ...(input.showShortcutsCard
      ? [
          {
            id: "shortcuts" as const,
            label: "shortcuts.settings.navLabel",
            hideTitle: true,
            items: [
              { id: "shortcuts", label: "shortcuts.settings.navLabel", icon: "keyboard" as const },
            ],
          },
        ]
      : []),
    ...(hasConnectionGroup
      ? [
          {
            id: "connection" as const,
            label: "settings.tabConnection",
            items: [
              ...(input.remoteAccessAvailable
                ? [
                    { id: "remote-lan", label: "remoteAccess.lanTitle", icon: "network" as const },
                    {
                      id: "remote-gateways",
                      label: "gateways.relayTitle",
                      icon: "globe" as const,
                    },
                  ]
                : []),
              ...(input.showRemoteHostsCard
                ? [
                    {
                      id: "remote-hosts",
                      label: "peers.connectionsTitle",
                      icon: "monitor-cloud" as const,
                    },
                  ]
                : []),
              ...(input.remoteAccessAvailable
                ? [
                    {
                      id: "remote-auth",
                      label: "remoteAccess.authTitle",
                      icon: "shield" as const,
                      badge: input.pendingCount > 0 ? input.pendingCount : undefined,
                    },
                  ]
                : []),
            ],
          },
        ]
      : []),
    {
      id: "agents",
      label: "settings.agents",
      items: AGENT_RUNTIMES.map(({ id, icon, settingsSectionKey }) => {
        const hint = resolveAgentNavHint(input.agentItems[id]);
        return {
          id,
          icon,
          label: settingsSectionKey,
          ...(hint ? { hint } : {}),
        };
      }),
    },
  ];
}

const GENERAL_MAP: Record<string, { sectionId: string; elementId: string }> = {
  "#settings-system": { sectionId: "appearance", elementId: "settings-general" },
  "#settings-general": { sectionId: "appearance", elementId: "settings-general" },
  "#settings-appearance": { sectionId: "appearance", elementId: "settings-appearance" },
  "#settings-language": { sectionId: "language", elementId: "settings-language" },
  "#settings-auto-read": { sectionId: "auto-read", elementId: "settings-auto-read" },
  "#settings-alerts": { sectionId: "alerts", elementId: "settings-alerts" },
  "#settings-user-name": { sectionId: "user-name", elementId: "settings-user-name" },
  "#settings-desktop-shell": { sectionId: "desktop-shell", elementId: "settings-desktop-shell" },
  "#settings-external-editor": {
    sectionId: "external-editor",
    elementId: "settings-external-editor",
  },
  "#settings-about": { sectionId: "about", elementId: "settings-about" },
  "#settings-app-update": { sectionId: "about", elementId: "settings-about" },
};

const CONNECTION_MAP: Record<string, { sectionId: string; elementId: string; localOnly: boolean }> =
  {
    "#settings-connection": {
      sectionId: "remote-gateways",
      elementId: "settings-connection",
      localOnly: false,
    },
    "#settings-remote-gateways": {
      sectionId: "remote-gateways",
      elementId: "settings-remote-gateways",
      localOnly: false,
    },
    "#settings-remote-access": {
      sectionId: "remote-gateways",
      elementId: "settings-remote-gateways",
      localOnly: false,
    },
    "#settings-remote-lan": {
      sectionId: "remote-lan",
      elementId: "settings-remote-lan",
      localOnly: true,
    },
    "#settings-remote-gate": {
      sectionId: "remote-gateways",
      elementId: "settings-remote-gate",
      localOnly: true,
    },
    "#settings-remote-gate-origin": {
      sectionId: "remote-gateways",
      elementId: "settings-remote-gate-origin",
      localOnly: false,
    },
    "#settings-remote-hosts": {
      sectionId: "remote-hosts",
      elementId: "settings-remote-hosts",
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
  if (hash === "#settings-shortcuts") {
    return {
      group: "shortcuts",
      sectionId: "shortcuts",
      elementId: "settings-shortcuts",
    };
  }
  const connection = CONNECTION_MAP[hash];
  if (connection) {
    if (!localAccessAvailable && connection.localOnly) {
      return {
        group: "connection",
        sectionId: "remote-gateways",
        elementId: "settings-remote-gateways",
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
