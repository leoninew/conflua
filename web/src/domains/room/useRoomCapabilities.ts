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

type Cached<Result> = {
  expires: number;
  context: string;
  promise: Promise<Result>;
  resolved?: Result;
};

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
  const entry: Cached<Result> = { expires: Date.now() + 60_000, context, promise: load() };
  cache.set(key, entry);
  void entry.promise.then(
    (value) => {
      if (cache.get(key) === entry) {
        entry.resolved = value;
      }
    },
    () => {
      if (cache.get(key) === entry) {
        cache.delete(key);
      }
    },
  );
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
    skillError.value = undefined;
    if (!active) {
      skills.value = { skills: [], errors: [] };
      skillsLoading.value = false;
      return;
    }
    const current = room();
    const currentChannel = channelId();
    if (!current || !currentChannel) {
      requested = false;
      skills.value = { skills: [], errors: [] };
      skillsLoading.value = false;
      return;
    }
    const runtimes = normalizedTargetRuntimes();
    const existing = validCacheEntry(current, currentChannel, runtimes);
    if (!existing) {
      skills.value = { skills: [], errors: [] };
      skillsLoading.value = false;
      if (shouldReload) {
        requested = true;
        void loadSkills(false);
      } else {
        requested = false;
      }
      return;
    }
    requested = true;
    if (existing.resolved !== undefined) {
      skills.value = existing.resolved;
      skillsLoading.value = false;
      return;
    }
    skills.value = { skills: [], errors: [] };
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
      `${room()?.id ?? ""}\0${room()?.workspacePath ?? ""}\0${channelId() ?? ""}\0${normalizedTargetRuntimes().join(",")}`,
    () => {
      const current = room();
      const nextChannelContext = `${current?.id ?? ""}\0${current?.workspacePath ?? ""}\0${channelId() ?? ""}`;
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
    const now = Date.now();
    for (const [key, entry] of skillCache.entries()) {
      if (entry.resolved === undefined || entry.expires <= now) {
        skillCache.delete(key);
      }
    }
    skillsLoading.value = false;
  }
  function resume(): void {
    active = true;
    if (!requested) {
      return;
    }
    const current = room();
    const currentChannel = channelId();
    if (current && currentChannel) {
      const existing = validCacheEntry(current, currentChannel, normalizedTargetRuntimes());
      if (existing?.resolved !== undefined) {
        skills.value = existing.resolved;
        skillsLoading.value = false;
        return;
      }
    }
    void loadSkills(false);
  }
  onScopeDispose(() => {
    pause();
    skillCache.clear();
  });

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
