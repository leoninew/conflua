import { afterEach, expect, it, vi } from "vitest";

import PairingView from "@/domains/remote/PairingView.vue";
import { verifyRemoteAccess } from "@/domains/remote/remoteNavigation";
import { createPairing } from "@/services/pairingApi";
import { enableLanMode, resetRemoteContextForTest } from "@/services/remoteContext";
import { dispatch, findNodes, mountComponent, textContent } from "../../fixtures/componentRenderer";

vi.mock("@/components/AppInput.vue", async () => ({
  default: (await import("../../fixtures/componentRenderer")).InputStub,
}));
vi.mock("vue-router", () => ({
  useRoute: () => ({ query: { instance: "other-pc" } }),
  useRouter: () => ({ replace: vi.fn(), push: vi.fn() }),
}));
vi.mock("@/domains/remote/remoteNavigation", () => ({ verifyRemoteAccess: vi.fn() }));
vi.mock("@/services/pairingApi", () => ({
  defaultDeviceLabel: () => "Browser",
  createPairing: vi.fn(),
}));

afterEach(() => {
  resetRemoteContextForTest();
  vi.resetAllMocks();
  vi.unstubAllGlobals();
});

it("locks pairing to the LAN host and displays all six digits of the confirmation code", async () => {
  enableLanMode("pc-home-01", "Office PC");
  vi.mocked(verifyRemoteAccess).mockResolvedValue("unpaired");
  vi.mocked(createPairing).mockResolvedValue({
    requestId: "pair-1",
    instanceId: "pc-home-01",
    confirmCode: "012345",
    status: "pending",
    expiresAt: new Date(Date.now() + 60_000).toISOString(),
  });
  const { root, unmount } = mountComponent(PairingView);
  try {
    const forms = () => findNodes(root, (target) => target.tag === "form");
    await vi.waitFor(() => expect(forms()).toHaveLength(1));
    expect(textContent(findNodes(root, (target) => target.tag === "code")[0])).toBe("Office PC");
    expect(
      findNodes(root, (target) => target.tag === "button" && target.props.type !== "submit"),
    ).toHaveLength(0);
    expect(
      findNodes(root, (target) => target.tag === "input").map((target) => target.props.id),
    ).toEqual(["remote-device-label"]);
    await dispatch(forms()[0], "onSubmit", { preventDefault() {} });
    expect(createPairing).toHaveBeenCalledWith(
      "pc-home-01",
      { deviceLabel: "Browser" },
      expect.any(AbortSignal),
    );
    expect(
      textContent(
        findNodes(root, (target) => target.props["data-testid"] === "pairing-confirm-code")[0],
      ),
    ).toBe("012345");
  } finally {
    unmount();
  }
});

it.each(["android", "browser", "desktop"])(
  "gates the native switch shortcut in %s",
  async (shell) => {
    const openServerSwitcher = vi.fn();
    vi.stubGlobal("window", {
      ...(shell !== "browser" ? { __confluaAndroidShell: { openServerSwitcher } } : {}),
      ...(shell === "desktop" ? { pywebview: {} } : {}),
    });
    vi.mocked(verifyRemoteAccess).mockResolvedValue("unpaired");
    const { root, unmount } = mountComponent(PairingView);
    try {
      const shortcuts = findNodes(
        root,
        (node) => node.tag === "button" && textContent(node).trim() === "Switch server",
      );
      expect(shortcuts).toHaveLength(shell === "android" ? 1 : 0);
      if (shell === "android") {
        await dispatch(shortcuts[0], "onClick");
        expect(openServerSwitcher.mock.calls).toEqual([[]]);
      }
    } finally {
      unmount();
    }
  },
);
