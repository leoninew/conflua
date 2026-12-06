import { afterEach, describe, expect, it } from "vitest";

import {
  closeInstanceSwitcher,
  openInstanceSwitcher,
  useRemoteInstanceSwitcher,
} from "@/domains/remote/instanceSwitcher";

describe("instanceSwitcher", () => {
  afterEach(() => {
    closeInstanceSwitcher();
  });

  it("opens and closes shared switcher dialog state", () => {
    const switcher = useRemoteInstanceSwitcher();
    expect(switcher.open.value).toBe(false);

    openInstanceSwitcher();
    expect(switcher.open.value).toBe(true);

    switcher.closeSwitcher();
    expect(switcher.open.value).toBe(false);
  });
});
