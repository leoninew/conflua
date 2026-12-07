import type * as RekaUi from "reka-ui";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { h, nextTick, reactive, ref, type SetupContext } from "vue";

import SettingsPage from "@/domains/settings/SettingsPage.vue";
import { dispatch, findNodes, mountComponent } from "../../fixtures/componentRenderer";

const route = reactive({ hash: "" });
const available = ref(true);
vi.mock("vue-router", () => ({ useRoute: () => route, useRouter: () => ({}) }));
vi.mock("@/services/remoteAccessBridge", () => ({ useRemoteAccessBridge: () => ({ available }) }));

function card(name: string) {
  return {
    props: { sectionId: { type: String, required: true }, runtime: String },
    setup: (props: { sectionId: string; runtime?: string }) => () =>
      h("section", { id: props.sectionId, card: props.runtime ?? name }),
  };
}
vi.mock("@/domains/settings/UserNameSettingsCard.vue", () => ({ default: card("user-name") }));
vi.mock("@/domains/settings/LanguageSettingsCard.vue", () => ({ default: card("language") }));
vi.mock("@/domains/settings/RemoteAccessCard.vue", () => ({ default: card("remote-access") }));
vi.mock("@/domains/settings/AgentSettingsCard.vue", () => ({ default: card("agent") }));

vi.mock("reka-ui", async (importOriginal) => {
  const reka = await importOriginal<typeof RekaUi>();
  return {
    ...reka,
    TabsList: {
      setup(_: unknown, { slots }: SetupContext) {
        return () => h("nav", slots.default?.());
      },
    },
    TabsTrigger: {
      props: { value: { type: String, required: true } },
      setup(props: { value: string }, { slots }: SetupContext) {
        const tabs = reka.injectTabsRootContext();
        return () =>
          h(
            "button",
            { tab: props.value, onClick: () => tabs.changeModelValue(props.value) },
            slots.default?.(),
          );
      },
    },
    TabsContent: {
      props: { value: { type: String, required: true } },
      setup(props: { value: string }, { slots }: SetupContext) {
        const tabs = reka.injectTabsRootContext();
        return () => (tabs.modelValue.value === props.value ? h("main", slots.default?.()) : null);
      },
    },
  };
});

const system = ["user-name", "language"];
const agents = ["codex", "antigravity", "grok", "claude"];
const focus = vi.fn();
const scrollIntoView = vi.fn();
let unmount: (() => void) | undefined;

function mount() {
  const page = mountComponent(SettingsPage);
  unmount = page.unmount;
  const tabs = () => findNodes(page.root, (node) => Boolean(node.props.tab));
  const cards = () => findNodes(page.root, (node) => node.tag === "section");
  vi.stubGlobal("document", {
    getElementById: vi.fn((id: string) =>
      findNodes(page.root, (node) => node.props.id === id).length
        ? { focus, scrollIntoView }
        : null,
    ),
  });
  return {
    tabs: () => tabs().map((node) => node.props.tab),
    cards: () => cards().map((node) => node.props.card),
    select: (tab: string) =>
      dispatch(
        tabs().find((node) => node.props.tab === tab)!,
        "onClick",
      ),
  };
}

beforeEach(() => {
  available.value = true;
  route.hash = "";
  vi.clearAllMocks();
});
afterEach(() => {
  unmount?.();
  vi.unstubAllGlobals();
});

describe("SettingsPage", () => {
  it("switches between the system, connection and agent cards", async () => {
    const page = mount();
    expect(page.tabs()).toEqual(["system", "connection", "agents"]);
    expect(page.cards()).toEqual(system);
    await page.select("agents");
    expect(page.cards()).toEqual(agents);
    await page.select("connection");
    expect(page.cards()).toEqual(["remote-access"]);
    await page.select("system");
    expect(page.cards()).toEqual(system);
  });

  it("handles a connection deep link as remote access becomes available and unavailable", async () => {
    available.value = false;
    route.hash = "#settings-remote-access";
    const page = mount();
    expect(page.tabs()).toEqual(["system", "agents"]);
    expect(page.cards()).toEqual(system);
    available.value = true;
    await nextTick();
    expect(page.cards()).toEqual(["remote-access"]);
    available.value = false;
    await nextTick();
    expect(page.tabs()).toEqual(["system", "agents"]);
    expect(page.cards()).toEqual(system);
  });

  it("opens and scrolls to group and card hashes on entry and navigation", async () => {
    route.hash = "#settings-codex";
    const page = mount();
    for (const [section, expected] of [
      ...[...agents, "agents"].map((name) => [name, agents] as const),
      ...["connection", "remote-access"].map((name) => [name, ["remote-access"]] as const),
      ...[...system, "system"].map((name) => [name, system] as const),
    ]) {
      route.hash = `#settings-${section}`;
      await nextTick();
      await nextTick();
      expect(page.cards()).toEqual(expected);
      expect(document.getElementById).toHaveBeenCalledWith(`settings-${section}`);
      expect(focus).toHaveBeenCalledWith({ preventScroll: true });
      expect(scrollIntoView).toHaveBeenCalledWith({ block: "start" });
      vi.clearAllMocks();
    }
  });
});
