import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { h, nextTick, type SetupContext } from "vue";
import DesktopPeerSwitcher from "@/domains/remote/DesktopPeerSwitcher.vue";
import {
  activePeer,
  captureRemoteTarget,
  isDesktopShell,
  notifyRemoteRevoked,
  resetRemoteContextForTest,
  selectDesktopPeer,
} from "@/services/remoteContext";
import * as peers from "@/services/remotePeersApi";
import type { PairingTicket } from "@/services/pairingApi";
import { dispatch, findNodes, mountComponent, textContent } from "../../fixtures/componentRenderer";
import { desktopPeer } from "../../fixtures/desktopPeer";

vi.mock("@/services/remotePeersApi", () => ({
  listPeers: vi.fn(),
  createPeer: vi.fn(),
  renamePeer: vi.fn(),
  deletePeer: vi.fn(),
  checkPeerAccess: vi.fn(),
  requestPeerPairing: vi.fn(),
  pollPeerPairing: vi.fn(),
  claimPeerPairing: vi.fn(),
}));
vi.mock("@/components/AppDialog.vue", () => ({
  default: {
    setup(_: unknown, { slots }: SetupContext) {
      return () => h("section", slots.default?.());
    },
  },
}));
vi.mock("@/components/AppInput.vue", async () => ({
  default: (await import("../../fixtures/componentRenderer")).InputStub,
}));
vi.mock("@/components/AppSelect.vue", () => ({
  default: {
    emits: ["update:modelValue"],
    setup(_: unknown, { emit }: SetupContext) {
      return () => h("select", { onChange: (mode: string) => emit("update:modelValue", mode) });
    },
  },
}));

const target = desktopPeer();
const pending = {
  requestId: "pair-4",
  instanceId: "studio",
  confirmCode: "000419",
  status: "pending" as const,
  expiresAt: "2099-01-01T00:00:00Z",
};
let unmount: (() => void) | undefined;

function render() {
  const view = mountComponent(DesktopPeerSwitcher, {
    desktopShell: isDesktopShell(),
    onSelect: selectDesktopPeer,
  });
  unmount = view.unmount;
  const nodes = (tag: string) => findNodes(view.root, (node) => node.tag === tag);
  const button = (label: string) =>
    nodes("button").find(
      (node) => textContent(node).includes(label) || node.props["aria-label"] === label,
    )!;
  return {
    ...view,
    nodes,
    click: (label: string) => dispatch(button(label), "onClick"),
    submit: () => dispatch(nodes("form")[0], "onSubmit", { preventDefault() {} }),
  };
}

beforeEach(() => {
  vi.stubGlobal("window", { pywebview: { api: {} } });
  vi.mocked(peers.listPeers).mockResolvedValue([target]);
  vi.mocked(peers.requestPeerPairing).mockResolvedValue(pending);
});
afterEach(() => {
  unmount?.();
  resetRemoteContextForTest();
  vi.resetAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

it("shows the browser entry only after a successful local management probe", async () => {
  vi.stubGlobal("window", {});
  vi.mocked(peers.listPeers).mockRejectedValueOnce(new Error());
  const unavailable = render();
  await nextTick();
  expect(unavailable.nodes("footer")).toHaveLength(0);
  unavailable.unmount();
  const available = render();
  await nextTick();
  await nextTick();
  expect(textContent(available.root)).toContain("This PC");
});

it("selects a paired host, renames it, then removes the active host and returns to local", async () => {
  const view = render();
  vi.mocked(peers.checkPeerAccess).mockResolvedValue({ state: "authorized", target });
  await view.click("Switch host");
  await nextTick();
  await view.click("Studio PC");
  await nextTick();
  expect(textContent(view.root)).toContain("Studio PCLAN");
  await view.click("Switch host");
  await nextTick();
  await view.click("Rename Studio PC");
  await dispatch(view.nodes("input")[0], "onInput", "Lab");
  vi.mocked(peers.renamePeer).mockResolvedValue({ ...target, label: "Lab" });
  await view.submit();
  await nextTick();
  expect(activePeer.value?.label).toBe("Lab");
  await view.click("Remove Lab");
  await view.submit();
  await nextTick();
  expect(peers.deletePeer).toHaveBeenCalledWith(target.targetId);
  expect(activePeer.value).toBeUndefined();
});

it("validates Gate input, preserves a six-digit code, polls and selects the claimed peer", async () => {
  vi.useFakeTimers();
  const gate = desktopPeer({ mode: "gate", baseUrl: "https://gate.example" });
  vi.mocked(peers.createPeer).mockResolvedValue({ ...gate, status: "unpaired", hasGrant: false });
  vi.mocked(peers.pollPeerPairing).mockResolvedValue({ ...pending, status: "approved" });
  vi.mocked(peers.claimPeerPairing).mockResolvedValue(gate);
  const view = render();
  await view.click("Switch host");
  await nextTick();
  await view.click("Add a host");
  await dispatch(view.nodes("select")[0], "onChange", "gate");
  await view.submit();
  expect(view.nodes("p").filter((node) => node.props.role === "alert")).toHaveLength(2);
  expect(peers.createPeer).not.toHaveBeenCalled();
  await dispatch(view.nodes("input")[0], "onInput", gate.baseUrl);
  await dispatch(view.nodes("input")[1], "onInput", gate.instanceId);
  await view.submit();
  await vi.advanceTimersByTimeAsync(0);
  expect(peers.createPeer).toHaveBeenCalledWith({
    mode: "gate",
    baseUrl: gate.baseUrl,
    instanceId: gate.instanceId,
    label: "",
  });
  expect(textContent(view.nodes("code")[0])).toBe("000419");
  await vi.advanceTimersByTimeAsync(1500);
  expect(peers.claimPeerPairing).toHaveBeenCalledWith(
    gate.targetId,
    "pair-4",
    expect.any(AbortSignal),
  );
  expect(textContent(view.root)).toContain("Studio PCGate");
  await view.click("Return to this PC");
  expect(activePeer.value).toBeUndefined();
});

it("opens pairing on revocation and ignores an approval arriving after return to local", async () => {
  vi.useFakeTimers();
  selectDesktopPeer(target);
  const view = render();
  let approve!: (ticket: PairingTicket) => void;
  vi.mocked(peers.pollPeerPairing).mockReturnValue(
    new Promise((resolve) => {
      approve = resolve;
    }),
  );
  notifyRemoteRevoked("grant_revoked", captureRemoteTarget());
  await vi.advanceTimersByTimeAsync(1500);
  expect(textContent(view.root)).toContain("000419");
  await view.click("Return to this PC");
  approve({ ...pending, status: "approved" });
  await nextTick();
  expect(peers.claimPeerPairing).not.toHaveBeenCalled();
  expect(activePeer.value).toBeUndefined();
});
