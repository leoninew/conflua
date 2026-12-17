import { describe, expect, it } from "vitest";

import { buildMessageDeepLink, readSeqQuery, stripSeqQuery } from "@/domains/room/messageDeepLink";

describe("messageDeepLink", () => {
  it("parses only strict positive integers from ?seq=", () => {
    expect(readSeqQuery({ seq: "42" })).toBe(42);
    expect(readSeqQuery({ seq: ["15", "99"] })).toBe(15);
    expect(readSeqQuery({ seq: "0" })).toBeUndefined();
    expect(readSeqQuery({ seq: "-5" })).toBeUndefined();
    expect(readSeqQuery({ seq: "1.5" })).toBeUndefined();
    expect(readSeqQuery({ seq: "12abc" })).toBeUndefined();
    expect(readSeqQuery({})).toBeUndefined();
  });

  it("strips seq while preserving device and other query params", () => {
    expect(stripSeqQuery({ seq: "42", device: "pc-01", tab: "chat" })).toEqual({
      device: "pc-01",
      tab: "chat",
    });
  });

  it("builds local and remote GATE deep links cleanly", () => {
    expect(
      buildMessageDeepLink({
        channelId: "ch/1",
        seq: 12,
      }),
    ).toBe("/channel/ch%2F1?seq=12");

    expect(
      buildMessageDeepLink({
        channelId: "ch-1",
        seq: 12,
        origin: "https://conflua.example.com/",
        baseUrl: "/app/",
        serverDeviceId: "pc-studio",
        isRemoteGate: true,
      }),
    ).toBe("https://conflua.example.com/app/channel/ch-1?seq=12&device=pc-studio");

    expect(
      buildMessageDeepLink({
        channelId: "ch-1",
        seq: 8,
        origin: "http://192.168.1.5:9081",
        serverDeviceId: "pc-studio",
        isRemoteGate: false,
      }),
    ).toBe("http://192.168.1.5:9081/channel/ch-1?seq=8");
  });
});
