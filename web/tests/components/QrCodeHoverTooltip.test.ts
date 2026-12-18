import { describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    TooltipProvider: passthrough,
    TooltipRoot: passthrough,
    TooltipTrigger: passthrough,
    TooltipPortal: passthrough,
    TooltipContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "tooltip", class: attrs.class }, slots.default?.()),
    TooltipArrow: () => h("span", { class: "tooltip-arrow-stub" }),
  };
});

import QrCodeHoverTooltip from "@/components/QrCodeHoverTooltip.vue";
import { renderQrSvg } from "@/utils/qrCode";

describe("QrCodeHoverTooltip", () => {
  it("renders the fixed-size QR SVG directly inside the tooltip box when value is non-empty", async () => {
    const url = "http://192.168.1.20:9082";
    const app = createSSRApp({
      render: () =>
        h(
          QrCodeHoverTooltip,
          {
            value: ` ${url} `,
            label: "LAN connection QR code",
          },
          {
            default: () => h("button", { type: "button", class: "trigger-btn" }, "QR"),
          },
        ),
    });

    const html = await renderToString(app);
    expect(html).toContain('class="trigger-btn"');
    expect(html).toContain(
      '<div role="tooltip" class="app-tooltip qr-hover-tooltip"><!--[--><svg class="qr-code-svg"',
    );
    expect(html).toContain('role="img"');
    expect(html).toContain('aria-label="LAN connection QR code"');
    expect(html).toContain('width="156"');
    expect(html).toContain('height="156"');
    expect(html).toContain("width:156px;height:156px;");
    expect(html).toContain(renderQrSvg(url).pathData);

    // Custom size keeps exact fixed pixel dimensions regardless of long URL version
    const longUrl = `https://gate.example.com/remote/pair?device=${"a".repeat(90)}`;
    const customApp = createSSRApp({
      render: () =>
        h(
          QrCodeHoverTooltip,
          {
            value: longUrl,
            label: "GATE connection QR code",
            size: 180,
          },
          {
            default: () => h("button", { type: "button" }, "QR"),
          },
        ),
    });

    const customHtml = await renderToString(customApp);
    expect(customHtml).toContain('width="180"');
    expect(customHtml).toContain('height="180"');
    expect(customHtml).toContain("width:180px;height:180px;");
    expect(customHtml).toContain(renderQrSvg(longUrl).pathData);
  });

  it("renders only the default slot when value is empty or null", async () => {
    for (const emptyValue of [null, undefined, "", "   "]) {
      const app = createSSRApp({
        render: () =>
          h(
            QrCodeHoverTooltip,
            {
              value: emptyValue,
              label: "LAN connection QR code",
            },
            {
              default: () => h("button", { type: "button", class: "trigger-btn" }, "QR"),
            },
          ),
      });

      const html = await renderToString(app);
      expect(html).toBe('<!--[--><button type="button" class="trigger-btn">QR</button><!--]-->');
    }
  });
});
