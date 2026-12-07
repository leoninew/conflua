import { afterEach, describe, expect, it, vi } from "vitest";

import { copyText } from "@/utils/clipboard";

describe("clipboard on HTTP origins", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("uses the Clipboard API when available", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    await copyText("message");
    expect(writeText).toHaveBeenCalledWith("message");
  });

  it.each([true, false])(
    "cleans up the selection and restores focus after execCommand returns %s",
    async (success) => {
      class Focusable {
        focus = vi.fn();
        closest = () => null;
      }
      const previousFocus = new Focusable();
      const textarea = {
        value: "",
        style: {},
        focus: vi.fn(),
        select: vi.fn(),
        setSelectionRange: vi.fn(),
        remove: vi.fn(),
      };
      const execCommand = vi.fn(() => success);
      vi.stubGlobal("HTMLElement", Focusable);
      vi.stubGlobal("document", {
        body: { appendChild: vi.fn() },
        activeElement: previousFocus,
        createElement: () => textarea,
        execCommand,
      });
      vi.stubGlobal("navigator", {});
      const copy = copyText("http://192.168.1.10:9082/");
      if (success) {
        await copy;
      } else {
        await expect(copy).rejects.toThrow("Clipboard unavailable");
      }
      expect(textarea.value).toBe("http://192.168.1.10:9082/");
      expect(textarea.select).toHaveBeenCalledOnce();
      expect(textarea.setSelectionRange).toHaveBeenCalledWith(0, textarea.value.length);
      expect(execCommand).toHaveBeenCalledWith("copy");
      expect(textarea.remove).toHaveBeenCalledOnce();
      expect(previousFocus.focus).toHaveBeenCalledOnce();
    },
  );
});
