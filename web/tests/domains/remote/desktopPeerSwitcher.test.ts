import { afterEach, describe, expect, it, vi } from "vitest";
import { createRenderer, h, nextTick, ref, type Ref } from "vue";
import {
  provideDesktopPeerSwitcher,
  useDesktopPeerSwitcher,
} from "@/domains/remote/desktopPeerSwitcher";
import { apiClient } from "@/services/api";
import { desktopPeer } from "../../fixtures/desktopPeer";

const noopNode = () => ({});
const { createApp } = createRenderer({
  patchProp: () => {},
  insert: () => {},
  remove: () => {},
  createElement: noopNode,
  createText: noopNode,
  createComment: noopNode,
  setText: () => {},
  setElementText: () => {},
  parentNode: () => null,
  nextSibling: () => null,
});

function mountSwitcherHost(enabled: Ref<boolean>, desktopShell: Ref<boolean>) {
  let state!: ReturnType<typeof useDesktopPeerSwitcher>;
  const child = {
    setup() {
      state = useDesktopPeerSwitcher();
      return () => null;
    },
  };
  const app = createApp({
    setup() {
      provideDesktopPeerSwitcher(enabled, desktopShell, vi.fn());
      return () => h(child);
    },
  });
  app.mount({});
  return { state, unmount: () => app.unmount() };
}

function flushPromises() {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

describe("provideDesktopPeerSwitcher", () => {
  afterEach(() => vi.restoreAllMocks());

  it("loads the local host label in desktop shell and clears it when local mode disables", async () => {
    const view = desktopPeer();
    const get = vi
      .spyOn(apiClient, "get")
      .mockResolvedValue({ data: { targets: [view], localLabel: "WORK-PC" } });
    const enabled = ref(true);
    const desktopShell = ref(true);
    const { state, unmount } = mountSwitcherHost(enabled, desktopShell);

    expect(state.available.value).toBe(true);
    await flushPromises();
    expect(get).toHaveBeenCalledWith("/local/remote-peers", expect.any(Object));
    expect(state.localLabel.value).toBe("WORK-PC");

    enabled.value = false;
    await nextTick();
    expect(state.available.value).toBe(false);
    expect(state.localLabel.value).toBe("");
    unmount();
  });

  it("enables the switcher in a local browser only when /local/remote-peers responds", async () => {
    const get = vi
      .spyOn(apiClient, "get")
      .mockResolvedValueOnce({ data: { targets: [], localLabel: "BROWSER-HOST" } });
    const enabled = ref(true);
    const desktopShell = ref(false);
    const { state, unmount } = mountSwitcherHost(enabled, desktopShell);

    expect(state.available.value).toBe(false);
    await flushPromises();
    expect(get).toHaveBeenCalledOnce();
    expect(state.available.value).toBe(true);
    expect(state.localLabel.value).toBe("BROWSER-HOST");
    unmount();
  });
});
