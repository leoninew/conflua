import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

import { afterEach, describe, expect, it } from "vitest";

import {
  DEFAULT_API_PROXY_TARGET,
  normalizeLoopbackHttpUrl,
  readLiveRuntimeEndpointUrl,
  resolveViteApiProxyTarget,
} from "./viteApiProxyTarget";

const tempDirs: string[] = [];

function createTempUserRoot(): string {
  const dir = mkdtempSync(path.join(tmpdir(), "conflua-vite-proxy-"));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop();
    if (dir) {
      rmSync(dir, { recursive: true, force: true });
    }
  }
});

describe("resolveViteApiProxyTarget", () => {
  it("prefers explicit VITE_API_PROXY_TARGET over runtime.json", () => {
    const userRoot = createTempUserRoot();
    writeFileSync(
      path.join(userRoot, "runtime.json"),
      JSON.stringify({ pid: 4242, url: "http://127.0.0.1:56503" }),
    );

    expect(
      resolveViteApiProxyTarget({
        configuredTarget: " http://127.0.0.1:9999/ ",
        userRoot,
        isProcessAlive: () => true,
      }),
    ).toBe("http://127.0.0.1:9999");
  });

  it("uses live loopback URL from runtime.json when configuredTarget is unset", () => {
    const userRoot = createTempUserRoot();
    writeFileSync(
      path.join(userRoot, "runtime.json"),
      JSON.stringify({ pid: 4242, url: "http://127.0.0.1:56503/" }),
    );

    expect(
      resolveViteApiProxyTarget({
        userRoot,
        isProcessAlive: (pid) => pid === 4242,
      }),
    ).toBe("http://127.0.0.1:56503");
  });

  it("falls back to default 9081 when runtime.json is missing, stale, malformed, or non-loopback", () => {
    const missingRoot = createTempUserRoot();
    expect(resolveViteApiProxyTarget({ userRoot: missingRoot })).toBe(DEFAULT_API_PROXY_TARGET);

    const staleRoot = createTempUserRoot();
    writeFileSync(
      path.join(staleRoot, "runtime.json"),
      JSON.stringify({ pid: 4242, url: "http://127.0.0.1:56503" }),
    );
    expect(
      resolveViteApiProxyTarget({
        userRoot: staleRoot,
        isProcessAlive: () => false,
      }),
    ).toBe(DEFAULT_API_PROXY_TARGET);

    const badJsonRoot = createTempUserRoot();
    writeFileSync(path.join(badJsonRoot, "runtime.json"), "{not-json");
    expect(readLiveRuntimeEndpointUrl(badJsonRoot, () => true)).toBeUndefined();

    const nonObjectRoot = createTempUserRoot();
    writeFileSync(path.join(nonObjectRoot, "runtime.json"), "[]");
    expect(readLiveRuntimeEndpointUrl(nonObjectRoot, () => true)).toBeUndefined();
    writeFileSync(path.join(nonObjectRoot, "runtime.json"), "null");
    expect(readLiveRuntimeEndpointUrl(nonObjectRoot, () => true)).toBeUndefined();

    const invalidPidRoot = createTempUserRoot();
    writeFileSync(
      path.join(invalidPidRoot, "runtime.json"),
      JSON.stringify({ pid: 0, url: "http://127.0.0.1:9081" }),
    );
    expect(readLiveRuntimeEndpointUrl(invalidPidRoot, () => true)).toBeUndefined();
    writeFileSync(
      path.join(invalidPidRoot, "runtime.json"),
      JSON.stringify({ pid: "4242", url: "http://127.0.0.1:9081" }),
    );
    expect(readLiveRuntimeEndpointUrl(invalidPidRoot, () => true)).toBeUndefined();

    const nonLoopbackRoot = createTempUserRoot();
    writeFileSync(
      path.join(nonLoopbackRoot, "runtime.json"),
      JSON.stringify({ pid: 4242, url: "http://192.168.1.20:9081" }),
    );
    expect(
      resolveViteApiProxyTarget({
        userRoot: nonLoopbackRoot,
        isProcessAlive: () => true,
      }),
    ).toBe(DEFAULT_API_PROXY_TARGET);

    expect(normalizeLoopbackHttpUrl("http://localhost:9082/extra")).toBe("http://localhost:9082");
    expect(normalizeLoopbackHttpUrl("https://127.0.0.1:9443/")).toBe("https://127.0.0.1:9443");
    expect(normalizeLoopbackHttpUrl("http://[::1]:9081")).toBe("http://[::1]:9081");
    expect(normalizeLoopbackHttpUrl("http://127.0.0.1:0")).toBeUndefined();
    expect(normalizeLoopbackHttpUrl("file:///tmp/x")).toBeUndefined();
  });
});
