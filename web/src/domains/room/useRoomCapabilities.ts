import { computed, onScopeDispose, ref, watch } from "vue";
import type { MessageDescriptor } from "@/i18n";
import en from "@/i18n/en";

import { describeApiError } from "@/services/api";
import { fetchRoomSkills } from "@/services/roomApi";
import type { Room, SkillCatalog } from "@/services/roomApi";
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

export function useRoomCapabilities(
  room: () => Room | undefined,
  channelId: () => string | undefined,
) {
  const skillCache = new Map<string, Cached<SkillCatalog>>();
  const controllers = new Set<AbortController>();
  const skills = ref<SkillCatalog>({ skills: [], errors: [] });
  const skillsLoading = ref(false);
  const skillError = ref<MessageDescriptor>();
  let skillVersion = 0;
  let active = true;
  let requested = false;

  function request<Result>(load: (signal: AbortSignal) => Promise<Result>): Promise<Result> {
    const controller = new AbortController();
    controllers.add(controller);
    return load(controller.signal).finally(() => controllers.delete(controller));
  }

  function validCacheEntry(
    current: Room,
    currentChannel: string,
  ): Cached<SkillCatalog> | undefined {
    const existing = skillCache.get(channelCacheKey(current.id, currentChannel, "skills"));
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
    const version = ++skillVersion;
    skills.value = { skills: [], errors: [] };
    skillError.value = undefined;
    skillsLoading.value = true;
    try {
      const result = await cached(
        skillCache,
        channelCacheKey(current.id, currentChannel, "skills"),
        current.workspacePath,
        () => request((signal) => fetchRoomSkills(current.id, force, signal, currentChannel)),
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

  function syncFromCache(): void {
    const version = ++skillVersion;
    requested = false;
    skills.value = { skills: [], errors: [] };
    skillError.value = undefined;
    skillsLoading.value = false;
    if (!active) {
      return;
    }
    const current = room();
    const currentChannel = channelId();
    if (!current || !currentChannel) {
      return;
    }
    const existing = validCacheEntry(current, currentChannel);
    if (!existing) {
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
    () => JSON.stringify([room()?.id, room()?.workspacePath, channelId()]),
    () => syncFromCache(),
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
    if (requested && !skillError.value && validCacheEntry(current, currentChannel)) {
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
