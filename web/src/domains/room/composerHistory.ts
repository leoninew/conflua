import type { Member, RoomMessage, SkillReference } from "@/services/roomApi";

export type ComposerHistoryEntry = Pick<RoomMessage, "id" | "content" | "capabilities">;

export type ComposerHistoryStep =
  | { handled: false }
  | { handled: true; action: "stay" }
  | { handled: true; action: "fill"; entry: ComposerHistoryEntry; skills: SkillReference[] }
  | { handled: true; action: "clear" };

function entrySkills(entry: ComposerHistoryEntry): SkillReference[] {
  return (entry.capabilities ?? []).filter(
    (reference): reference is SkillReference => reference.type === "skill",
  );
}

export function humanHistoryMessages(
  messages: readonly RoomMessage[],
  members: readonly Pick<Member, "id" | "kind">[],
): ComposerHistoryEntry[] {
  const humanIds = new Set(
    members.filter((member) => member.kind === "human").map((member) => member.id),
  );
  return messages
    .filter((message) => humanIds.has(message.senderId))
    .map(({ id, content, capabilities }) => ({ id, content, capabilities }));
}

export function createComposerHistory() {
  let activeId: string | undefined;

  function reset(): void {
    activeId = undefined;
  }

  function step(
    direction: "up" | "down",
    content: string,
    entries: readonly ComposerHistoryEntry[],
  ): ComposerHistoryStep {
    if (activeId !== undefined) {
      const index = entries.findIndex((entry) => entry.id === activeId);
      if (index === -1 || entries[index].content !== content) {
        activeId = undefined;
      } else if (direction === "up") {
        if (index === 0) {
          return { handled: true, action: "stay" };
        }
        const entry = entries[index - 1];
        activeId = entry.id;
        return { handled: true, action: "fill", entry, skills: entrySkills(entry) };
      } else {
        if (index === entries.length - 1) {
          activeId = undefined;
          return { handled: true, action: "clear" };
        }
        const entry = entries[index + 1];
        activeId = entry.id;
        return { handled: true, action: "fill", entry, skills: entrySkills(entry) };
      }
    }

    if (direction !== "up" || content !== "" || !entries.length) {
      return { handled: false };
    }
    const entry = entries[entries.length - 1];
    activeId = entry.id;
    return { handled: true, action: "fill", entry, skills: entrySkills(entry) };
  }

  return {
    step,
    reset,
    isBrowsing: () => activeId !== undefined,
  };
}
