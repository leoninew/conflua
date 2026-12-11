import { afterEach, expect, it, vi } from "vitest";
import { renderMessage } from "@/domains/room/messageMarkdown";
import { channelCacheKey } from "@/services/cacheKeys";
import {
  activePeer,
  getRemoteSessionGeneration,
  isDesktopShell,
  isLocalTarget,
  onRemoteInstanceChange,
  resetRemoteContextForTest,
  selectDesktopPeer,
  syncActiveDesktopPeer,
} from "@/services/remoteContext";
import {
  pickDesktopDirectory,
  useDesktopPathPickerCapabilities,
} from "@/services/desktopPathPicker";
import { desktopPeer } from "../fixtures/desktopPeer";

afterEach(() => {
  resetRemoteContextForTest();
  vi.unstubAllGlobals();
});

it("keeps the shell local while changing rendered images, drafts and native picker capabilities", async () => {
  const pick = vi.fn().mockResolvedValue({ status: "selected", path: "C:\\work" });
  vi.stubGlobal("window", { pywebview: { api: { pick_directory: pick, pick_file: pick } } });
  const capabilities = useDesktopPathPickerCapabilities();
  const draftKey = () => channelCacheKey("room", "channel", "draft");
  const local = draftKey();
  const markdown = "![preview](/api/channel/ch/image/id?size=large#view)";
  const pending = pickDesktopDirectory();
  selectDesktopPeer(desktopPeer());
  expect(isDesktopShell()).toBe(true);
  expect(isLocalTarget()).toBe(false);
  expect(capabilities.canPickDirectory.value).toBe(false);
  expect(capabilities.canPickFile.value).toBe(false);
  expect(await pending).toBeNull();
  await expect(pickDesktopDirectory()).rejects.toThrow("unavailable");
  expect(pick).toHaveBeenCalledOnce();
  expect(draftKey()).toBe("conflua:p:peer%20%2F2:room:room:channel:channel:draft");
  expect(renderMessage(markdown).html).toContain(
    'src="/local/remote-proxy/peer%20%2F2/api/channel/ch/image/id?size=large#view"',
  );
  expect(renderMessage("[docs](https://docs.example)").html).toContain(
    'target="_blank" rel="noopener noreferrer"',
  );
  selectDesktopPeer(undefined);
  expect(isLocalTarget()).toBe(true);
  expect(draftKey()).toBe(local);
  expect(capabilities.canPickDirectory.value).toBe(true);
  expect(renderMessage(markdown).html).toContain('src="/api/channel/ch/image/id?size=large#view"');
  capabilities.stop();
});

it("syncs active desktop peer metadata in place without resetting the active session", () => {
  const initial = desktopPeer({ targetId: "peer-1", label: "Old Name", status: "authorized" });
  selectDesktopPeer(initial);
  const initialGeneration = getRemoteSessionGeneration();
  const switches: Array<[string | undefined, string | undefined]> = [];
  const off = onRemoteInstanceChange((next, prev) => switches.push([next, prev]));

  expect(syncActiveDesktopPeer(desktopPeer({ targetId: "peer-2", label: "Other" }))).toBe(false);
  expect(activePeer.value?.label).toBe("Old Name");

  expect(syncActiveDesktopPeer({ ...initial })).toBe(false);

  const renamed = { ...initial, label: "New Name", updatedAt: "2026-12-11T04:00:00Z" };
  expect(syncActiveDesktopPeer(renamed)).toBe(true);
  expect(activePeer.value?.label).toBe("New Name");
  expect(getRemoteSessionGeneration()).toBe(initialGeneration);
  expect(switches).toEqual([]);

  const revoked = { ...renamed, status: "revoked" as const, hasGrant: false };
  expect(syncActiveDesktopPeer(revoked)).toBe(true);
  expect(activePeer.value?.status).toBe("revoked");
  expect(getRemoteSessionGeneration()).toBe(initialGeneration + 1);
  expect(switches).toEqual([["peer-1", "peer-1"]]);

  off();
});
