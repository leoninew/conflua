import { computed, onScopeDispose, ref, watch } from "vue";
import type { MessageDescriptor } from "@/i18n";
import en from "@/i18n/en";

import { normalizeSkillTargetRuntimes } from "@/domains/room/skillTargetRuntimes";
import { describeApiError } from "@/services/api";
import { fetchRoomSkills } from "@/services/roomApi";
import type { AgentRuntime, Room, SkillCatalog } from "@/services/roomApi";
import { channelCacheKey } from "@/services/cacheKeys";

export type ComposerCatalog = {
  skills: SkillCatalog["skills"];
  skillsLoading: boolean;
  issues: MessageDescriptor[];
};

type Cached<Result> = { expires: number; context: string; promise: Promise<Result> };

function cached<Result>(
  cache: Map<string, Cached<Result>>,
  key: string,
  context: string,
  load: () => Promise<Result>,
  force: boolean,
): Promise<Result> {
  const existing = cache.get(key);
  if (!force && existing && existing.context === context && existing.expires > Date.now()) {
    return existing.promise;
  }
  const entry = { expires: Date.now() + 60_000, context, promise: load() };
  cache.set(key, entry);
  void entry.promise.catch(() => {
    if (cache.get(key) === entry) {
      cache.delete(key);
    }
  });
  return entry.promise;
}

function skillCacheKey(
  roomId: string,
  channelId: string,
  runtimes: readonly AgentRuntime[],
): string {
  const base = channelCacheKey(roomId, channelId, "skills");
  return runtimes.length > 0 ? `${base}:${runtimes.join(",")}` : base;
}

export function useRoomCapabilities(
  room: () => Room | undefined,
  channelId: () => string | undefined,
  targetRuntimes: () => readonly AgentRuntime[] = () => [],
) {
  const skillCache = new Map<string, Cached<SkillCatalog>>();
  const controllers = new Set<AbortController>();
  const skills = ref<SkillCatalog>({ skills: [], errors: [] });
  const skillsLoading = ref(false);
  const skillError = ref<MessageDescriptor>();
  let skillVersion = 0;
  let active = true;
  let requested = false;
  let lastChannelContext: string | undefined;

  function normalizedTargetRuntimes(): AgentRuntime[] {
    return normalizeSkillTargetRuntimes(targetRuntimes());
  }

  function request<Result>(load: (signal: AbortSignal) => Promise<Result>): Promise<Result> {
    const controller = new AbortController();
    controllers.add(controller);
    return load(controller.signal).finally(() => controllers.delete(controller));
  }

  function validCacheEntry(
    current: Room,
    currentChannel: string,
    runtimes: readonly AgentRuntime[],
  ): Cached<SkillCatalog> | undefined {
    const existing = skillCache.get(skillCacheKey(current.id, currentChannel, runtimes));
    if (existing && existing.context === current.workspacePath && existing.expires > Date.now()) {
      return existing;
    }
    return undefined;
  }

  async function loadSkills(force = false): Promise<void> {
    if (!active) {
      return;
    }
    const current = room();
    const currentChannel = channelId();
    if (!current || !currentChannel) {
      skillVersion++;
      skills.value = { skills: [], errors: [] };
      skillError.value = undefined;
      skillsLoading.value = false;
      return;
    }
    const runtimes = normalizedTargetRuntimes();
    const version = ++skillVersion;
    skills.value = { skills: [], errors: [] };
    skillError.value = undefined;
    skillsLoading.value = true;
    try {
      const result = await cached(
        skillCache,
        skillCacheKey(current.id, currentChannel, runtimes),
        current.workspacePath,
        () =>
          request((signal) => fetchRoomSkills(current.id, force, signal, currentChannel, runtimes)),
        force,
      );
      if (version === skillVersion) {
        skills.value = result;
      }
    } catch (caught) {
      if (version === skillVersion) {
        skillError.value = describeApiError(caught, "errors.skills");
      }
    } finally {
      if (version === skillVersion) {
        skillsLoading.value = false;
      }
    }
  }

  function syncFromCache(sameChannelContext: boolean): void {
    const shouldReload = sameChannelContext && requested;
    const version = ++skillVersion;
    if (!sameChannelContext) {
      requested = false;
    }
    skills.value = { skills: [], errors: [] };
    skillError.value = undefined;
    skillsLoading.value = false;
    if (!active) {
      return;
    }
    const current = room();
    const currentChannel = channelId();
    if (!current || !currentChannel) {
      requested = false;
      return;
    }
    const runtimes = normalizedTargetRuntimes();
    const existing = validCacheEntry(current, currentChannel, runtimes);
    if (!existing) {
      if (shouldReload) {
        requested = true;
        void loadSkills(false);
      } else {
        requested = false;
      }
      return;
    }
    requested = true;
    skillsLoading.value = true;
    void existing.promise
      .then((result) => {
        if (version === skillVersion) {
          skills.value = result;
        }
      })
      .catch((caught) => {
        if (version === skillVersion) {
          skillError.value = describeApiError(caught, "errors.skills");
        }
      })
      .finally(() => {
        if (version === skillVersion) {
          skillsLoading.value = false;
        }
      });
  }

  watch(
    () =>
      JSON.stringify([
        room()?.id,
        room()?.workspacePath,
        channelId(),
        normalizedTargetRuntimes().join(","),
      ]),
    () => {
      const current = room();
      const nextChannelContext = JSON.stringify([current?.id, current?.workspacePath, channelId()]);
      const sameChannelContext =
        lastChannelContext !== undefined && nextChannelContext === lastChannelContext;
      lastChannelContext = nextChannelContext;
      syncFromCache(sameChannelContext);
    },
    { immediate: true },
  );

  function ensureLoaded(): void {
    if (!active) {
      requested = true;
      return;
    }
    const current = room();
    const currentChannel = channelId();
    if (!current || !currentChannel) {
      return;
    }
    const runtimes = normalizedTargetRuntimes();
    if (requested && !skillError.value && validCacheEntry(current, currentChannel, runtimes)) {
      return;
    }
    requested = true;
    void loadSkills(false);
  }

  function pause(): void {
    active = false;
    skillVersion++;
    controllers.forEach((controller) => controller.abort());
    skillCache.clear();
    skillsLoading.value = false;
  }
  function resume(): void {
    active = true;
    if (requested) {
      void loadSkills(false);
    }
  }
  onScopeDispose(pause);

  const catalog = computed<ComposerCatalog>(() => ({
    skills: skills.value.skills,
    skillsLoading: skillsLoading.value,
    issues: [
      ...(skillError.value ? [skillError.value] : []),
      ...skills.value.errors.map((issue) => ({
        key: Object.hasOwn(en.errors, issue.code) ? `errors.${issue.code}` : "errors.skills",
      })),
    ],
  }));

  function refresh(): void {
    requested = true;
    void loadSkills(true);
  }

  return { catalog, ensureLoaded, refresh, pause, resume };
}
