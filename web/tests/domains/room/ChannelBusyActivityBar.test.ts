import { createPinia, setActivePinia } from "pinia";
import { describe, expect, it, vi } from "vitest";
import { createRenderer, createSSRApp, h, nextTick, ssrContextKey, type Component } from "vue";
import { renderToString } from "vue/server-renderer";

import ChannelBusyActivityBar from "@/domains/room/ChannelBusyActivityBar.vue";
import { createAppI18n } from "@/i18n";
import type { Member, Session } from "@/services/roomApi";

const busyManagedAgent: Member = {
  id: "m-busy-managed",
  kind: "agent",
  sessionId: "s-1",
  name: "前端开发",
  initials: "前",
  presence: "busy",
  activity: "Running Vitest",
  activitySource: "claude",
  hostingMode: "managed",
  observedAt: null,
  deletedAt: null,
};

const availableAgent: Member = {
  id: "m-idle",
  kind: "agent",
  sessionId: "s-2",
  name: "后端开发",
  initials: "后",
  presence: "available",
  activity: "",
  activitySource: "codex",
  hostingMode: "managed",
  observedAt: null,
  deletedAt: null,
};

const busyExternalAgent: Member = {
  id: "m-busy-external",
  kind: "agent",
  sessionId: null,
  name: "外部代理",
  initials: "外",
  presence: "busy",
  activity: "Reviewing diff",
  activitySource: "codex",
  hostingMode: "external",
  observedAt: null,
  deletedAt: null,
};

const sessions: Session[] = [
  {
    id: "s-1",
    name: "Claude Session",
    provider: "claude",
    runtime: "claude",
    presence: "busy",
    observedAt: null,
  },
];

describe("ChannelBusyActivityBar", () => {
  it("renders busy agents with activity summary and interactive button only for managed sessions", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18n = createAppI18n("zh-CN");

    const app = createSSRApp({
      render: () =>
        h(ChannelBusyActivityBar, {
          members: [busyManagedAgent, availableAgent, busyExternalAgent],
          sessions,
        }),
    });
    app.use(pinia);
    app.use(i18n);
    const html = await renderToString(app);

    expect(html).toContain('data-testid="channel-busy-activity-bar"');
    expect(html).toContain('data-testid="busy-agent-m-busy-managed"');
    expect(html).toContain("前端开发");
    expect(html).toContain("Running Vitest");
    expect(html).toMatch(/<button[^>]*data-testid="busy-agent-m-busy-managed"/);

    expect(html).toContain('data-testid="busy-agent-m-busy-external"');
    expect(html).toContain("Reviewing diff");
    expect(html).toMatch(/<div[^>]*data-testid="busy-agent-m-busy-external"/);

    expect(html).not.toContain('data-testid="busy-agent-m-idle"');
  });

  it("computes busyAgentEntries with runtime and canInspect gating for managed vs external sessions", async () => {
    interface MockNode {
      tag: string;
      parent: MockNode | null;
      children: MockNode[];
    }
    const renderer = createRenderer<MockNode, MockNode>({
      patchProp: () => undefined,
      insert: (child, parent) => {
        child.parent = parent;
        parent.children.push(child);
      },
      remove: () => undefined,
      createElement: (tag): MockNode => ({ tag, parent: null, children: [] }),
      createText: (): MockNode => ({ tag: "#text", parent: null, children: [] }),
      createComment: (): MockNode => ({ tag: "#comment", parent: null, children: [] }),
      setText: () => undefined,
      setElementText: () => undefined,
      parentNode: (node) => node.parent,
      nextSibling: () => null,
    });

    const onOpenActivity = vi.fn();
    let exposed: { $: { setupState: Record<string, unknown> } } | null = null;
    const BarMount = {
      ...ChannelBusyActivityBar,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;
    const pinia = createPinia();
    setActivePinia(pinia);
    const app = renderer.createApp({
      render: () =>
        h(BarMount, {
          members: [busyManagedAgent, availableAgent, busyExternalAgent],
          sessions,
          onOpenActivity,
          ref: (instance: unknown) => {
            exposed = instance as { $: { setupState: Record<string, unknown> } } | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });
    await nextTick();

    const entries = exposed!.$.setupState.busyAgentEntries as Array<{
      member: Member;
      name: string;
      runtime: string | undefined;
      activityText: string;
      canInspect: boolean;
    }>;
    expect(entries).toHaveLength(2);
    expect(entries[0]).toMatchObject({
      member: busyManagedAgent,
      name: "前端开发",
      runtime: "claude",
      activityText: "Running Vitest",
      canInspect: true,
    });
    expect(entries[1]).toMatchObject({
      member: busyExternalAgent,
      name: "外部代理",
      runtime: "codex",
      activityText: "Reviewing diff",
      canInspect: false,
    });
    (exposed!.$.setupState.emit as (event: string, member: Member) => void)(
      "openActivity",
      entries[0]!.member,
    );
    expect(onOpenActivity).toHaveBeenCalledTimes(1);
    expect(onOpenActivity).toHaveBeenCalledWith(busyManagedAgent);
    app.unmount();
  });
});
