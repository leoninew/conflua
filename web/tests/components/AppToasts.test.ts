import { createPinia, setActivePinia } from "pinia";
import { describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    ToastProvider: passthrough,
    ToastRoot: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { class: attrs.class, "data-tone": attrs["data-tone"] }, slots.default?.()),
    ToastTitle: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { class: attrs.class }, slots.default?.()),
    ToastAction: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("button", { type: "button" }, slots.default?.()),
    ToastClose: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("button", { type: "button", ...attrs }, slots.default?.()),
    ToastViewport: () => h("ol", { class: "app-toast-viewport" }),
  };
});

import AppToasts from "@/components/AppToasts.vue";
import { createAppI18n, i18n } from "@/i18n";
import { useToastsStore } from "@/stores/toasts";

describe("AppToasts", () => {
  it("uses locale-appropriate colon formatting in zh-CN and en toast prefixes", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const toasts = useToastsStore();
    toasts.success({ key: "appMenu.themeSaved" });

    i18n.global.locale.value = "en";
    const enApp = createSSRApp({ render: () => h(AppToasts) });
    enApp.use(pinia);
    enApp.use(createAppI18n("en"));
    const enCtx: { teleports?: Record<string, string> } = {};
    await renderToString(enApp, enCtx);
    const enHtml = enCtx.teleports?.body ?? "";
    expect(enHtml).toContain("Completed: </span>Appearance updated");
    expect(enHtml).not.toContain("Completed：");

    i18n.global.locale.value = "zh-CN";
    const zhApp = createSSRApp({ render: () => h(AppToasts) });
    zhApp.use(pinia);
    zhApp.use(createAppI18n("zh-CN"));
    const zhCtx: { teleports?: Record<string, string> } = {};
    await renderToString(zhApp, zhCtx);
    const zhHtml = zhCtx.teleports?.body ?? "";
    expect(zhHtml).toContain("已完成：</span>外观已更新");
  });
});
