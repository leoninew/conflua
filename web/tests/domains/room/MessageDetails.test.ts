import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { Channel } from "@/services/channelApi";

type CapturedMenuItem = {
  label: string;
  disabled: boolean;
  onSelect?: () => void;
};

const capturedItems: CapturedMenuItem[] = [];

vi.mock("reka-ui", () => {
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  const DropdownMenuItem = (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    const rendered = slots.default?.() ?? [];
    const text = rendered
      .map((vnode) => (typeof vnode.children === "string" ? vnode.children : ""))
      .join("")
      .trim();
    const disabled = Boolean(props.disabled ?? attrs.disabled);
    const onSelect = attrs.onSelect ?? props.onSelect;
    capturedItems.push({
      label: text,
      disabled,
      onSelect: typeof onSelect === "function" ? (onSelect as () => void) : undefined,
    });
    return h("button", { type: "button", disabled }, rendered);
  };

  return {
    DropdownMenuContent: passthrough,
    DropdownMenuItem,
    DropdownMenuPortal: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
  };
});

import MessageDetails from "@/domains/room/MessageDetails.vue";

function makeArchivedChannel(overrides: Partial<Channel> = {}): Channel {
  return {
    id: "ch-arch",
    roomId: "room-1",
    name: "Archived API",
    description: "Archived description",
    workingPath: "D:/work/conflua",
    isDefault: false,
    status: "archived",
    workspaceKind: "existing",
    createdAt: null,
    archivedAt: "2026-12-01T00:00:00Z",
    ...overrides,
  };
}

describe("MessageDetails archived channel menu", () => {
  beforeEach(() => {
    capturedItems.length = 0;
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders Edit before Restore and Delete in archived channel details, respects busy, and emits editChannel", async () => {
    const i18n = createAppI18n("en");
    const archivedChannel = makeArchivedChannel();
    const onEditChannel = vi.fn();
    const onUnarchiveChannel = vi.fn();
    const onDeleteChannel = vi.fn();

    const mountWithBusy = async (busy: boolean) => {
      capturedItems.length = 0;
      const app = createSSRApp({
        setup() {
          return () =>
            h(MessageDetails, {
              readonly: true,
              roomId: "room-1",
              channelId: archivedChannel.id,
              channel: archivedChannel,
              members: [],
              sessions: [],
              busy,
              onEditChannel,
              onUnarchiveChannel,
              onDeleteChannel,
            });
        },
      });
      app.use(createPinia());
      app.use(i18n);
      await renderToString(app);
    };

    await mountWithBusy(false);

    expect(capturedItems.map((item) => item.label)).toEqual([
      i18n.global.t("common.edit"),
      i18n.global.t("channel.restoreAction"),
      i18n.global.t("common.delete"),
    ]);
    expect(capturedItems.every((item) => item.disabled === false)).toBe(true);

    capturedItems[0]!.onSelect?.();
    expect(onEditChannel).toHaveBeenCalledOnce();
    expect(onEditChannel).toHaveBeenCalledWith(archivedChannel);
    expect(onUnarchiveChannel).not.toHaveBeenCalled();
    expect(onDeleteChannel).not.toHaveBeenCalled();

    await mountWithBusy(true);
    expect(capturedItems[0]!.disabled).toBe(true);
  });
});
