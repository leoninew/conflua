import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import RoomSwitcher from "@/domains/room/RoomSwitcher.vue";
import { i18n } from "@/i18n";
import { useRoomsStore } from "@/stores/rooms";

vi.mock("@/stores/navigationActivity", () => ({
  useNavigationActivity: () => ({
    unread: new Map([["r2", new Set(["c2"])]]),
    subscribe: vi.fn(),
    wake: vi.fn(),
    presented: vi.fn(),
  }),
}));

async function renderRoomSwitcher(mobileMatches: boolean): Promise<string> {
  vi.stubGlobal("window", {
    matchMedia: () => ({
      matches: mobileMatches,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  });

  const pinia = createPinia();
  setActivePinia(pinia);

  const roomsStore = useRoomsStore();
  roomsStore.rooms = [
    {
      id: "r1",
      name: "Conflua",
      workspacePath: "/work/conflua",
      rawWorkspacePath: "/work/conflua",
      description: "",
    },
    {
      id: "r2",
      name: "Docs Portal",
      workspacePath: "/work/docs",
      rawWorkspacePath: "/work/docs",
      description: "",
    },
  ];

  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/", name: "room", component: { template: "<div />" } },
      { path: "/room/:roomId", name: "room-entry", component: { template: "<div />" } },
    ],
  });
  await router.push("/room/r1");
  await router.isReady();

  const app = createSSRApp(RoomSwitcher);
  app.use(pinia);
  app.use(i18n);
  app.use(router);
  return renderToString(app);
}

describe("RoomSwitcher", () => {
  beforeEach(() => {
    i18n.global.locale.value = "zh-CN";
  });

  afterEach(() => {
    i18n.global.locale.value = "en";
    vi.unstubAllGlobals();
  });

  it("renders horizontal draggable project tabs on desktop with active highlight, unread dot, path title, and add button", async () => {
    const html = await renderRoomSwitcher(false);

    expect(html).toContain("project-tabs-bar");
    expect(html).toContain("project-tabs-scroll");
    expect(html).toContain('data-room-id="r1"');
    expect(html).toContain('data-room-id="r2"');
    expect(html).toContain('aria-current="page"');
    expect(html).toContain('title="/work/conflua"');
    expect(html).toContain('title="/work/docs"');
    expect(html).toContain("navigation-message-dot");
    expect(html).toContain("project-tab-more");
    expect(html).toContain("project-switcher-add");
    expect(html).not.toContain("mobile-room-trigger");
    expect(html).not.toContain("project-switcher-trigger");
  });

  it("keeps MobileRoomPicker drawer trigger on mobile viewports", async () => {
    const html = await renderRoomSwitcher(true);

    expect(html).toContain("mobile-room-trigger");
    expect(html).toContain("Conflua");
    expect(html).not.toContain("project-tabs-bar");
  });
});
