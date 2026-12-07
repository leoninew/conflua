import { beforeEach, describe, expect, it, vi } from "vitest";
import { h, ref, type SetupContext } from "vue";

import RemoteAccessCard from "@/domains/settings/RemoteAccessCard.vue";
import {
  parseRemoteAccessSnapshot,
  useRemoteAccessBridge,
  type LanConfigInput,
  type RemoteAccessStateSnapshot,
} from "@/services/remoteAccessBridge";
import { dispatch, findNodes, mountComponent, textContent } from "../../fixtures/componentRenderer";

vi.mock("@/components/AppInput.vue", async () => ({
  default: (await import("../../fixtures/componentRenderer")).InputStub,
}));
vi.mock("@/components/AppCheckbox.vue", () => ({
  default: {
    props: { modelValue: { type: Boolean, required: true } },
    emits: ["update:modelValue"],
    setup(props: { modelValue: boolean }, { slots, emit }: SetupContext) {
      return () =>
        h(
          "button",
          {
            role: "checkbox",
            "aria-checked": props.modelValue,
            onClick: () => emit("update:modelValue", !props.modelValue),
          },
          slots.default?.(),
        );
    },
  },
}));
vi.mock("@/components/AppSelect.vue", () => ({
  default: {
    props: { modelValue: { type: String, required: true } },
    emits: ["update:modelValue"],
    setup(props: { modelValue: string }, { emit }: SetupContext) {
      return () =>
        h("select", {
          value: props.modelValue,
          onChange: (host: string) => emit("update:modelValue", host),
        });
    },
  },
}));
vi.mock("@/components/AppTooltip.vue", () => ({
  default: {
    setup(_: unknown, { slots }: SetupContext) {
      return () => h("div", [slots.default?.(), slots.content?.()]);
    },
  },
}));
vi.mock(import("@/services/remoteAccessBridge"), async (importOriginal) => ({
  ...(await importOriginal()),
  useRemoteAccessBridge: vi.fn(),
}));

const wifi = {
  host: "192.168.1.10",
  label: "Wi-Fi",
  url: "http://192.168.1.10:9082/",
  preferred: true,
};
const ethernet = {
  host: "192.168.1.11",
  label: "Ethernet",
  url: "http://192.168.1.11:9082/",
  preferred: false,
};
const device = { instanceId: "pc-home-01", deviceLabel: "Browser", fingerprint: "fingerprint" };
const timestamp = "2026-12-07T01:00:00Z";
const pending = {
  ...device,
  requestId: "request-1",
  confirmCode: "123456",
  receivedAt: timestamp,
  expiresAt: new Date(Date.now() + 60_000).toISOString(),
};
const grant = {
  ...device,
  grantId: "grant-1",
  createdAt: timestamp,
  firstUsedAt: null,
  lastSeenAt: null,
  revokedAt: null,
  status: "active",
};
const legacy = {
  config: {
    enabled: true,
    gateUrl: "https://gate.example",
    instanceId: device.instanceId,
    hasInstanceSecret: true,
    pairingUrl: null,
  },
  connectionStatus: "connected",
  lastError: null,
  connectedAt: timestamp,
  pendingPairings: [pending],
  grants: [grant],
};
const extended = {
  ...legacy,
  lan: {
    enabled: true,
    port: 9082,
    status: "listening",
    lastError: null,
    selectedHost: wifi.host,
    addresses: [wifi, ethernet],
    pairingUrl: wifi.url,
  },
  pendingPairings: [
    ...legacy.pendingPairings,
    { ...pending, requestId: "request-2", accessMode: "lan" },
  ],
  grants: [...legacy.grants, { ...grant, grantId: "grant-2", accessMode: "lan" }],
};

const snapshot = ref<RemoteAccessStateSnapshot | null>(null);
const setLanEnabled = vi.fn(async (enabled: boolean) => {
  const current = snapshot.value!;
  snapshot.value = {
    ...current,
    lan: { ...current.lan!, enabled, status: "disabled", pairingUrl: null },
  };
});
const saveLanConfig = vi.fn(async ({ host }: LanConfigInput) => {
  const current = snapshot.value!;
  snapshot.value = {
    ...current,
    lan: { ...current.lan!, selectedHost: host ?? null, pairingUrl: ethernet.url },
  };
});

describe("RemoteAccessCard", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(useRemoteAccessBridge).mockReturnValue({
      snapshot,
      error: ref(null),
      available: ref(true),
      refresh: vi.fn(),
      setLanEnabled,
      saveLanConfig,
      setEnabled: vi.fn(),
      saveConfig: vi.fn(),
      approve: vi.fn(),
      reject: vi.fn(),
      revoke: vi.fn(),
    });
  });

  function mount(state: unknown) {
    snapshot.value = parseRemoteAccessSnapshot(state);
    return mountComponent(RemoteAccessCard, { sectionId: "settings-remote-access" });
  }

  it("toggles the LAN listener and hides its link once disabled", async () => {
    const { root, unmount } = mount(extended);
    try {
      const checkbox = () => findNodes(root, (target) => target.props.role === "checkbox")[0];
      expect(checkbox().props["aria-checked"]).toBe(true);
      expect(textContent(root)).toContain(wifi.url);
      await dispatch(checkbox(), "onClick");
      expect(setLanEnabled).toHaveBeenCalledWith(false);
      expect(checkbox().props["aria-checked"]).toBe(false);
      expect(textContent(root)).not.toContain(wifi.url);
    } finally {
      unmount();
    }
  });

  it("rejects an out-of-range port without saving", async () => {
    const { root, unmount } = mount(extended);
    try {
      const [input] = findNodes(root, (target) => target.props.id === "remote-lan-port");
      const [form] = findNodes(root, (target) => target.tag === "form");
      await dispatch(input, "onInput", "80");
      await dispatch(form, "onSubmit", { preventDefault() {} });
      expect(findNodes(root, (target) => target.props.id === "remote-port-error")).toHaveLength(1);
      expect(input.props.invalid).toBe(true);
      expect(saveLanConfig).not.toHaveBeenCalled();
    } finally {
      unmount();
    }
  });

  it("updates the direct link and QR when selecting another adapter", async () => {
    const { root, unmount } = mount(extended);
    try {
      const qrPaths = () => findNodes(root, (target) => target.tag === "path");
      const [previousQr] = qrPaths();
      const previousPath = previousQr.props.d;
      const [select] = findNodes(root, (target) => target.props.id === "remote-lan-host");
      await dispatch(select, "onChange", ethernet.host);
      expect(saveLanConfig).toHaveBeenCalledWith({ host: ethernet.host });
      expect(textContent(root)).toContain(ethernet.url);
      expect(textContent(root)).not.toContain(wifi.url);
      expect(qrPaths()[0].props.d).toEqual(expect.any(String));
      expect(qrPaths()[0].props.d).not.toBe(previousPath);
    } finally {
      unmount();
    }
  });

  it.each([
    { name: "mixed snapshot", state: extended, badges: ["Gate", "LAN"] },
    { name: "legacy snapshot", state: legacy, badges: ["Gate"] },
  ])("displays sources in both lists for a $name", ({ state, badges }) => {
    const { root, unmount } = mount(state);
    try {
      for (const tag of ["ul", "tbody"]) {
        const [list] = findNodes(root, (target) => target.tag === tag);
        expect(
          findNodes(list, (target) => target.props.class === "source-badge").map(textContent),
        ).toEqual(badges);
      }
      expect(textContent(root)).toContain("Public gateway");
      expect(findNodes(root, (target) => target.props.role === "checkbox")).toHaveLength(
        state === legacy ? 0 : 1,
      );
    } finally {
      unmount();
    }
  });
});
