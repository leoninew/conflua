import { ref } from "vue";

import { describe, expect, it } from "vitest";

import { useRoomPanel } from "@/domains/room/useRoomPanel";
import type { RoomMessage } from "@/services/roomApi";

import { roomFixture } from "../../fixtures/room";

describe("room panel", () => {
  it("opens tasks alongside the filtered timeline and drops the task target on channel change", () => {
    const panel = useRoomPanel(() => roomFixture().messages);
    panel.selectMember("worker");
    panel.openTasks();
    expect(panel.drawerOpen.value).toBe(true);
    expect(panel.selectedMemberId.value).toBe("worker");
    expect(panel.target.value).toEqual({ kind: "tasks" });
    panel.changeChannel();
    expect(panel.target.value).toBeUndefined();
    expect(panel.selectedMemberId.value).toBeUndefined();
  });

  it("derives the last message from the current results when nothing is selected", () => {
    const messages = ref<RoomMessage[]>([]);
    const panel = useRoomPanel(() => messages.value);
    expect(panel.target.value).toBeUndefined();
    expect(panel.message.value).toBeUndefined();
    expect(panel.drawerOpen.value).toBe(false);
    messages.value = roomFixture().messages;
    expect(panel.message.value?.id).toBe(messages.value.at(-1)?.id);
    messages.value = [messages.value[0]];
    expect(panel.message.value?.id).toBe(messages.value[0].id);
    messages.value = [];
    expect(panel.message.value).toBeUndefined();
  });

  it("opens the drawer without changing selection and clears selection on close or room reset", () => {
    const messages = roomFixture().messages;
    const panel = useRoomPanel(() => messages);
    panel.selectMember("test-worker");
    panel.drawerOpen.value = false;
    panel.openDrawer();
    expect(panel.drawerOpen.value).toBe(true);
    expect(panel.target.value).toEqual({ kind: "member", id: "test-worker" });
    panel.closeDetails();
    panel.openDrawer();
    expect(panel.target.value).toBeUndefined();
    expect(panel.message.value?.id).toBe(messages.at(-1)?.id);
    expect(panel.drawerOpen.value).toBe(true);
    panel.reset();
    expect(panel.target.value).toBeUndefined();
    expect(panel.selectedMemberId.value).toBeUndefined();
    expect(panel.drawerOpen.value).toBe(false);
    expect(panel.message.value?.id).toBe(messages.at(-1)?.id);
  });

  it("keeps explicit selection across result changes and updates only matching receipts", () => {
    const [selected, newer] = roomFixture().messages;
    const messages = ref([selected]);
    const panel = useRoomPanel(() => messages.value);
    panel.selectMessage(selected);
    messages.value = [newer];
    panel.syncMessages([newer]);
    expect(panel.message.value?.id).toBe(selected.id);
    const completed = {
      ...selected,
      deliveries: selected.deliveries.map((delivery) => ({
        ...delivery,
        status: "received" as const,
      })),
    };
    panel.syncMessages([completed, newer]);
    expect(panel.message.value).toEqual(completed);
    messages.value = [];
    expect(panel.message.value?.id).toBe(selected.id);
    panel.closeDetails();
    panel.syncMessages([newer]);
    expect(panel.target.value).toBeUndefined();
    expect(panel.message.value).toBeUndefined();
    messages.value = [newer];
    expect(panel.message.value?.id).toBe(newer.id);
  });

  it("preserves the drawer state when selecting and clearing a member", () => {
    const id = "test-worker";
    const panel = useRoomPanel(() => roomFixture().messages);

    panel.openDrawer();
    panel.drawerOpen.value = false;

    expect(panel.selectMember(id)).toBe(true);
    expect(panel.target.value).toEqual({ kind: "member", id });
    expect(panel.queueScope.value).toEqual({ memberId: id });
    expect(panel.drawerOpen.value).toBe(false);

    expect(panel.selectMember(id)).toBe(false);
    expect(panel.drawerOpen.value).toBe(false);

    expect(panel.selectMember(undefined)).toBe(true);
    expect(panel.target.value).toBeUndefined();
    expect(panel.queueScope.value).toEqual({});
    expect(panel.drawerOpen.value).toBe(false);

    panel.openDrawer();
    panel.selectMember(id);
    expect(panel.drawerOpen.value).toBe(true);
    expect(panel.target.value).toEqual({ kind: "member", id });
  });

  it("opens a collapsed drawer only through its explicit control", () => {
    const [first, next] = roomFixture().messages;
    const messages = ref([first]);
    const panel = useRoomPanel(() => messages.value);
    panel.selectMessage(first);
    panel.openDrawer();
    panel.drawerOpen.value = false;

    messages.value = [first, next];
    panel.syncMessages([first, next]);
    expect(panel.drawerOpen.value).toBe(false);

    panel.selectMessage(next);
    expect(panel.message.value?.id).toBe(next.id);
    expect(panel.drawerOpen.value).toBe(false);

    panel.selectMessage(first);
    expect(panel.drawerOpen.value).toBe(false);
    panel.openDrawer();
    expect(panel.drawerOpen.value).toBe(true);
  });

  it.each([false, true])(
    "selects channel details without changing filters or the drawer state (%s)",
    (drawerOpen) => {
      const messages = roomFixture().messages;
      const panel = useRoomPanel(() => messages);
      panel.drawerOpen.value = drawerOpen;
      panel.selectMember("test-worker");

      panel.selectChannel("channel-default");
      panel.syncMessages(messages);

      expect(panel.target.value).toEqual({ kind: "channel", id: "channel-default" });
      expect(panel.message.value).toBeUndefined();
      expect(panel.queueScope.value).toEqual({});
      expect(panel.selectedMemberId.value).toBe("test-worker");
      expect(panel.drawerOpen.value).toBe(drawerOpen);

      panel.selectMessage(messages[0]);
      panel.selectChannel("channel-default");
      expect(panel.target.value).toEqual({ kind: "channel", id: "channel-default" });
      expect(panel.drawerOpen.value).toBe(drawerOpen);
    },
  );

  it.each([false, true])(
    "returns to the latest message on channel initialization without opening the drawer (%s)",
    (drawerOpen) => {
      const messages = ref(roomFixture().messages);
      const panel = useRoomPanel(() => messages.value);
      panel.drawerOpen.value = drawerOpen;
      panel.selectMember("test-worker");

      panel.changeChannel();
      messages.value = [];

      expect(panel.target.value).toBeUndefined();
      expect(panel.message.value).toBeUndefined();
      expect(panel.selectedMemberId.value).toBeUndefined();
      expect(panel.queueScope.value).toEqual({});
      expect(panel.drawerOpen.value).toBe(drawerOpen);

      messages.value = roomFixture().messages;
      expect(panel.message.value?.id).toBe(messages.value.at(-1)?.id);

      panel.reset();
      expect(panel.target.value).toBeUndefined();
      expect(panel.drawerOpen.value).toBe(false);
    },
  );

  it("treats a clicked channel as an explicit selection until another detail is chosen", () => {
    const [first, next] = roomFixture().messages;
    const messages = ref([first]);
    const panel = useRoomPanel(() => messages.value);
    panel.changeChannel();
    panel.selectChannel("channel-feature");

    messages.value = [first, next];
    panel.syncMessages(messages.value);
    expect(panel.target.value).toEqual({ kind: "channel", id: "channel-feature" });
    expect(panel.message.value).toBeUndefined();

    panel.selectMember("test-worker");
    expect(panel.target.value).toEqual({ kind: "member", id: "test-worker" });
    panel.selectMessage(first);
    expect(panel.message.value?.id).toBe(first.id);

    panel.selectChannel("channel-feature");
    panel.closeDetails();
    expect(panel.message.value?.id).toBe(next.id);
    panel.selectChannel("channel-feature");
    panel.selectMember(undefined);
    expect(panel.target.value).toBeUndefined();
    expect(panel.message.value?.id).toBe(next.id);
  });

  it("selects a group as a detail target and clears it when another member is chosen", () => {
    const panel = useRoomPanel(() => roomFixture().messages);
    expect(panel.selectGroup({ id: "group-core", name: "Core", parentGroupId: null })).toBe(false);

    expect(panel.target.value).toEqual({ kind: "group", id: "group-core" });
    expect(panel.selectedGroupId.value).toBe("group-core");
    expect(panel.selectedMemberId.value).toBeUndefined();

    panel.selectMember("test-worker");
    expect(panel.selectedGroupId.value).toBeUndefined();

    expect(panel.selectGroup({ id: "group-core", name: "Core", parentGroupId: null })).toBe(true);
    expect(panel.selectedMemberId.value).toBeUndefined();
    panel.selectMessage(roomFixture().messages[0]);
    expect(panel.selectedGroupId.value).toBeUndefined();

    panel.selectGroup({ id: "group-core", name: "Core", parentGroupId: null });
    panel.closeDetails();
    expect(panel.selectedGroupId.value).toBeUndefined();
    expect(panel.target.value).toBeUndefined();
  });

  it("selects the root folder as a group and clears the member filter", () => {
    const panel = useRoomPanel(() => roomFixture().messages);
    panel.selectMember("test-worker");

    expect(panel.selectGroup(null)).toBe(true);
    expect(panel.target.value).toEqual({ kind: "group", id: null });
    expect(panel.selectedGroupId.value).toBeNull();
    expect(panel.selectedMemberId.value).toBeUndefined();

    panel.closeDetails();
    expect(panel.selectedGroupId.value).toBeUndefined();
  });

  it("advances selection to newly arrived messages when the previous latest message was selected", () => {
    const [older, previousLatest] = roomFixture().messages;
    const newest = {
      ...previousLatest,
      id: "msg-newest",
      seq: previousLatest.seq + 1,
      content: "新回复",
    };
    const messages = ref([older, previousLatest]);
    const panel = useRoomPanel(() => messages.value);

    // Selecting the previous latest message follows subsequent new messages
    panel.selectMessage(previousLatest);
    messages.value = [older, previousLatest, newest];
    panel.followLatestMessage(newest, previousLatest.id);
    expect(panel.message.value?.id).toBe(newest.id);
    expect(panel.drawerOpen.value).toBe(false);

    // Selecting an older message stays pinned when another newer message arrives
    const evenNewer = { ...newest, id: "msg-even-newer", seq: newest.seq + 1 };
    panel.selectMessage(older);
    messages.value = [older, previousLatest, newest, evenNewer];
    panel.followLatestMessage(evenNewer, newest.id);
    expect(panel.message.value?.id).toBe(older.id);
  });

  it("shows member details without changing the timeline member filter or drawer state", () => {
    const messages = roomFixture().messages;
    const panel = useRoomPanel(() => messages);
    panel.selectMessage(messages[0]);

    panel.inspectMember("backend-worker");

    expect(panel.target.value).toEqual({ kind: "member", id: "backend-worker" });
    expect(panel.queueScope.value).toEqual({ memberId: "backend-worker" });
    expect(panel.message.value).toBeUndefined();
    expect(panel.selectedMemberId.value).toBeUndefined();
    expect(panel.drawerOpen.value).toBe(false);
  });
});
