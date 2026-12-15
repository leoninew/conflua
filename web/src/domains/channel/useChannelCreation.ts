import { computed, getCurrentScope, onScopeDispose, ref, watch } from "vue";

import { ApiClientError, describeApiError } from "@/services/api";
import { fetchRoomWorktreeContext, issueChannelId } from "@/services/channelApi";
import type { CreateChannel, RoomWorktreeContext } from "@/services/channelApi";
import type { JSONStorage } from "@/services/storage";
import { readJSON } from "@/services/storage";
import { channelCacheKey } from "@/services/cacheKeys";
import { useChannelsStore } from "@/stores/channels";

export type ChannelCreationStep = "form" | "creating" | "unknown";

const UNCERTAIN_CREATION_CODES = new Set([
  "worktree_operation_uncertain",
  "worktree_identity_mismatch",
]);

function isUncertainCreationError(caught: unknown): boolean {
  if (!(caught instanceof ApiClientError)) {
    return true;
  }
  if (caught.code && UNCERTAIN_CREATION_CODES.has(caught.code)) {
    return true;
  }
  return !(
    caught.kind === "http_error" &&
    caught.status !== undefined &&
    caught.status >= 400 &&
    caught.status < 500
  );
}

type PendingCreation = CreateChannel & { roomId: string };

export function useChannelCreation(
  roomId: () => string | undefined,
  sourceChannelId: () => string | undefined,
  storage: JSONStorage | undefined = typeof window === "undefined"
    ? undefined
    : window.sessionStorage,
) {
  const channels = useChannelsStore();
  const name = ref("");
  const description = ref("");
  const useWorktree = ref(false);
  const worktreeName = ref("");
  const baseBranch = ref("");
  const baseBranchTouched = ref(false);
  const worktreeContext = ref<RoomWorktreeContext>();
  const worktreeContextLoading = ref(false);
  const worktreeContextError = ref<string>();
  const step = ref<ChannelCreationStep>("form");
  const channelId = ref<string>();
  const error = ref<string>();
  const checking = ref(false);
  const busy = computed(() => checking.value || step.value === "creating");

  let syncingBaseBranch = false;
  let contextController: AbortController | undefined;

  function assignBaseBranch(value: string): void {
    syncingBaseBranch = true;
    try {
      baseBranch.value = value;
    } finally {
      syncingBaseBranch = false;
    }
  }

  function abortWorktreeContext(): void {
    contextController?.abort();
    contextController = undefined;
    worktreeContextLoading.value = false;
  }

  async function loadWorktreeContext(): Promise<void> {
    const room = roomId();
    if (!room || !useWorktree.value || step.value === "unknown") {
      return;
    }
    abortWorktreeContext();
    const controller = new AbortController();
    contextController = controller;
    worktreeContextLoading.value = true;
    worktreeContextError.value = undefined;
    try {
      const context = await fetchRoomWorktreeContext(room, controller.signal);
      if (
        controller.signal.aborted ||
        contextController !== controller ||
        !useWorktree.value ||
        step.value !== "form"
      ) {
        return;
      }
      worktreeContext.value = context;
      if (!baseBranchTouched.value && !baseBranch.value.trim()) {
        const defaultBranch = context.currentBranch ?? context.headShortCommit ?? "";
        if (defaultBranch) {
          assignBaseBranch(defaultBranch);
        }
      }
    } catch (caught) {
      if (controller.signal.aborted || contextController !== controller) {
        return;
      }
      worktreeContext.value = undefined;
      worktreeContextError.value = errorKey(caught, "errors.worktree_git_unavailable");
    } finally {
      if (contextController === controller) {
        contextController = undefined;
        worktreeContextLoading.value = false;
      }
    }
  }

  watch(
    baseBranch,
    () => {
      if (!syncingBaseBranch) {
        baseBranchTouched.value = true;
      }
    },
    { flush: "sync" },
  );

  watch([useWorktree, roomId], ([enabled, room], [prevEnabled, prevRoom]) => {
    if (!enabled) {
      abortWorktreeContext();
      worktreeContextError.value = undefined;
      return;
    }
    if (step.value === "unknown") {
      return;
    }
    if (room && (enabled !== prevEnabled || room !== prevRoom || !worktreeContext.value)) {
      void loadWorktreeContext();
    }
  });

  if (getCurrentScope()) {
    onScopeDispose(() => {
      abortWorktreeContext();
    });
  }

  function savePending(room: string, sourceChannel: string, value?: PendingCreation): void {
    if (!storage || !room) {
      return;
    }
    const key = channelCacheKey(room, sourceChannel, "channel-creation");
    if (value) {
      storage.setItem(key, JSON.stringify(value));
    } else {
      storage.removeItem(key);
    }
  }

  function reset(): void {
    abortWorktreeContext();
    name.value = "";
    description.value = "";
    useWorktree.value = false;
    worktreeName.value = "";
    assignBaseBranch("");
    baseBranchTouched.value = false;
    worktreeContext.value = undefined;
    worktreeContextError.value = undefined;
    step.value = "form";
    channelId.value = undefined;
    error.value = undefined;
    const room = roomId();
    const sourceChannel = sourceChannelId();
    const saved =
      storage && room && sourceChannel
        ? readJSON<PendingCreation | undefined>(
            storage,
            channelCacheKey(room, sourceChannel, "channel-creation"),
            undefined,
          )
        : undefined;
    if (
      saved?.roomId === room &&
      saved?.channelId &&
      typeof saved.name === "string" &&
      typeof saved.description === "string"
    ) {
      step.value = "unknown";
      channelId.value = saved.channelId;
      name.value = saved.name;
      description.value = saved.description;
      useWorktree.value = saved.useWorktree;
      worktreeName.value = typeof saved.worktreeName === "string" ? saved.worktreeName : "";
      assignBaseBranch(typeof saved.baseBranch === "string" ? saved.baseBranch : "");
      baseBranchTouched.value = true;
    }
  }

  async function submit(): Promise<boolean> {
    if (busy.value || step.value === "unknown") {
      return false;
    }
    const room = roomId();
    const sourceChannel = sourceChannelId();
    if (!room || !sourceChannel || !name.value.trim()) {
      return false;
    }
    const normalizedWorktreeName = useWorktree.value ? worktreeName.value.trim().toLowerCase() : "";
    const normalizedBaseBranch = useWorktree.value ? baseBranch.value.trim() : "";
    const form: Omit<CreateChannel, "channelId"> = {
      name: name.value.trim(),
      description: description.value.trim(),
      useWorktree: useWorktree.value,
      ...(normalizedWorktreeName ? { worktreeName: normalizedWorktreeName } : {}),
      ...(normalizedBaseBranch ? { baseBranch: normalizedBaseBranch } : {}),
    };
    step.value = "creating";
    error.value = undefined;
    channelId.value = undefined;
    try {
      channelId.value = await issueChannelId(room);
    } catch (caught) {
      error.value = errorKey(caught, "errors.channelCreate");
      step.value = "form";
      return false;
    }
    const request: CreateChannel = { ...form, channelId: channelId.value };
    try {
      savePending(room, sourceChannel, { roomId: room, ...request });
      await channels.create(room, request);
      savePending(room, sourceChannel);
      step.value = "form";
      return true;
    } catch (caught) {
      error.value = errorKey(caught, "errors.channelCreate");
      step.value = isUncertainCreationError(caught) ? "unknown" : "form";
      if (step.value === "form") {
        savePending(room, sourceChannel);
      }
      return false;
    }
  }

  async function lookup(selectedChannelId: string): Promise<boolean> {
    const room = roomId();
    const sourceChannel = sourceChannelId();
    if (!room || !sourceChannel || busy.value) {
      return false;
    }
    checking.value = true;
    error.value = undefined;
    try {
      const channel = await channels.lookup(room, selectedChannelId);
      if (channel.status === "archived" || channel.archivedAt) {
        error.value = "errors.channel_unavailable";
        return false;
      }
      savePending(room, sourceChannel);
      step.value = "form";
      return true;
    } catch (caught) {
      error.value = errorKey(caught, "errors.channelLoad");
      return false;
    } finally {
      checking.value = false;
    }
  }

  reset();

  return {
    name,
    description,
    useWorktree,
    worktreeName,
    baseBranch,
    baseBranchTouched,
    worktreeContext,
    worktreeContextLoading,
    worktreeContextError,
    step,
    channelId,
    error,
    busy,
    reset,
    abortWorktreeContext,
    loadWorktreeContext,
    submit,
    lookup,
  };
}

function errorKey(caught: unknown, fallback: string): string {
  return describeApiError(caught, fallback).key;
}
