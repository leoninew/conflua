import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useToastsStore } from "@/stores/toasts";

describe("toast state", () => {
  beforeEach(() => setActivePinia(createPinia()));

  it("retains the latest three notifications with their tones and distinct identities", () => {
    const toasts = useToastsStore();
    toasts.info({ key: "notice.roomCreated" });
    const first = toasts.success({ key: "notice.memberSaved" });
    const second = toasts.error({ key: "errors.save" });
    const third = toasts.success({ key: "notice.memberSaved" });

    expect(toasts.items).toEqual([
      { id: first, message: { key: "notice.memberSaved" }, tone: "success" },
      { id: second, message: { key: "errors.save" }, tone: "error" },
      { id: third, message: { key: "notice.memberSaved" }, tone: "success" },
    ]);
    expect(new Set(toasts.items.map((toast) => toast.id)).size).toBe(3);
  });

  it("dismisses only the requested notification and permits showing it again", () => {
    const toasts = useToastsStore();
    const first = toasts.success({ key: "notice.memberSaved" });
    const retained = toasts.error({ key: "errors.save" });

    toasts.dismiss(first);
    const repeated = toasts.success({ key: "notice.memberSaved" });

    expect(toasts.items.map((toast) => toast.id)).toEqual([retained, repeated]);
    expect(repeated).not.toBe(first);
  });

  it("attaches optional action buttons and invokes their callbacks without altering plain toasts", () => {
    const toasts = useToastsStore();
    const onNavigate = vi.fn();

    const plainId = toasts.info({ key: "notice.memberSaved" });
    const actionId = toasts.success(
      { key: "notice.memberMigrated", params: { channel: "前端" } },
      { action: { label: { key: "notice.goToChannel" }, onClick: onNavigate } },
    );

    const plainToast = toasts.items.find((item) => item.id === plainId);
    const actionToast = toasts.items.find((item) => item.id === actionId);
    expect(plainToast).toEqual({
      id: plainId,
      message: { key: "notice.memberSaved" },
      tone: "info",
    });
    expect("action" in (plainToast ?? {})).toBe(false);
    expect(actionToast?.action?.label).toEqual({ key: "notice.goToChannel" });

    actionToast?.action?.onClick();
    expect(onNavigate).toHaveBeenCalledOnce();
  });
});
