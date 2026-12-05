import { once } from "node:events";
import { readFileSync } from "node:fs";
import { createServer as createHttpServer, request } from "node:http";
import type { IncomingMessage } from "node:http";
import type { AddressInfo } from "node:net";
import type { Duplex } from "node:stream";
import { createServer as createViteServer } from "vite";
import type { ViteDevServer } from "vite";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createViteRemoteGateMock } from "../../scripts/viteRemoteGateMock";

type ErrorSample = { code: string; httpStatus: number; body: { code: string; error: string } };
type PairingSample = {
  requestId: string;
  instanceId: string;
  confirmCode: string;
  status: string;
  expiresAt: string;
};

const fixtures = new URL("../../../gate/protocol/v1/fixtures/", import.meta.url);
const errorFixture = JSON.parse(readFileSync(new URL("errors.json", fixtures), "utf8")) as {
  contentType: string;
  requestIdHeader: string;
  instanceHeader: string;
  instanceQueryParam: string;
  errors: ErrorSample[];
};
const pairingFixture = JSON.parse(readFileSync(new URL("pairing.json", fixtures), "utf8")) as {
  endpoints: Record<"access" | "createPairing" | "pairingStatus" | "claimPairing", string>;
  cookiePolicy: {
    grantPrefix: string;
    claimCookie: string;
    grantMaxAgeSeconds: number;
    pairingTtlSeconds: number;
    claimMemoryTtlSeconds: number;
    sameSite: string;
    path: string;
  };
  accessResponses: { state: string; instanceId: string }[];
  createPairingRequest: { deviceLabel: string };
  createPairingResponse: PairingSample;
  pairingStatusSamples: PairingSample[];
  claimPairingResponse: { status: string; instanceId: string; grantId: string };
};
const { cookiePolicy } = pairingFixture;
const instanceA = "pc-a";
const instanceB = "pc-b";

function endpoint(name: keyof typeof pairingFixture.endpoints, requestId = "") {
  return pairingFixture.endpoints[name].split(" ")[1].replace("{requestId}", requestId);
}

function route(instanceId: string) {
  return { [errorFixture.instanceHeader]: instanceId };
}

function query(instanceId: string) {
  return `${errorFixture.instanceQueryParam}=${instanceId}`;
}

function setCookie(response: Response) {
  return response.headers.get("set-cookie") ?? "";
}

function cookie(response: Response) {
  return setCookie(response).split(";")[0];
}

function expectCookie(response: Response, name: string, maxAge: number) {
  expect(cookie(response)).toMatch(new RegExp(`^${name}=.+$`));
  expect(setCookie(response).split("; ").slice(1)).toEqual(
    expect.arrayContaining([
      `Path=${cookiePolicy.path}`,
      `Max-Age=${maxAge}`,
      "HttpOnly",
      `SameSite=${cookiePolicy.sameSite}`,
    ]),
  );
  expect(setCookie(response)).not.toMatch(/\bSecure\b/i);
}

function expectError(
  status: number,
  contentType: string | null,
  id: string | null,
  body: unknown,
  code: string,
) {
  const sample = errorFixture.errors.find((entry) => entry.code === code);
  expect(sample).toBeDefined();
  expect(status).toBe(sample?.httpStatus);
  expect(contentType).toBe(errorFixture.contentType);
  expect(id).toMatch(/^req-/);
  expect(body).toEqual({ ...sample?.body, requestId: id });
}

async function expectHttpError(response: Response, code: string) {
  expectError(
    response.status,
    response.headers.get("content-type"),
    response.headers.get(errorFixture.requestIdHeader),
    await response.json(),
    code,
  );
}

async function readBody(message: IncomingMessage) {
  const chunks: Buffer[] = [];
  for await (const chunk of message) {
    chunks.push(Buffer.from(chunk));
  }
  return Buffer.concat(chunks).toString("utf8");
}

describe("Vite remote Gate mock", () => {
  let now: number;
  let origin: string;
  let vite: ViteDevServer;
  let upstream: ReturnType<typeof createHttpServer>;
  const upstreamSockets = new Set<Duplex>();
  const upgrades: IncomingMessage[] = [];

  beforeEach(async () => {
    now = Date.parse(pairingFixture.createPairingResponse.expiresAt) - 120_000;
    upgrades.length = 0;
    upstream = createHttpServer(async (req, res) => {
      const body = await readBody(req);
      res.setHeader("Set-Cookie", "upstream=kept-only-locally");
      if (req.url === "/api/image") {
        res.writeHead(200, { "Content-Type": "image/png" }).end("image");
      } else {
        res.end(JSON.stringify({ url: req.url, method: req.method, headers: req.headers, body }));
      }
    });
    upstream.on("upgrade", (req, socket) => {
      upgrades.push(req);
      upstreamSockets.add(socket);
      socket.once("close", () => upstreamSockets.delete(socket));
      socket.write(
        "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n",
      );
    });
    upstream.listen(0, "127.0.0.1");
    await once(upstream, "listening");
    vite = await createViteServer({
      configFile: false,
      logLevel: "silent",
      server: {
        host: "127.0.0.1",
        port: 0,
        watch: null,
        ws: false,
        proxy: {
          "/api": {
            target: `http://127.0.0.1:${(upstream.address() as AddressInfo).port}`,
            ws: true,
          },
        },
      },
      optimizeDeps: { noDiscovery: true, include: [] },
      plugins: [createViteRemoteGateMock("pc-extra", () => now)],
    });
    await vite.listen(0);
    origin = `http://127.0.0.1:${(vite.httpServer?.address() as AddressInfo).port}`;
  });

  afterEach(async () => {
    for (const socket of upstreamSockets) {
      socket.destroy();
    }
    await vite?.close();
    if (upstream?.listening) {
      upstream.close();
      await once(upstream, "close");
    }
  });

  function get(path: string, headers: Record<string, string> = {}) {
    return fetch(origin + path, { headers });
  }

  function post(path: string, body?: object, headers: Record<string, string> = {}) {
    return fetch(origin + path, {
      method: "POST",
      headers: { Origin: origin, "Content-Type": "application/json", ...headers },
      body: body && JSON.stringify(body),
    });
  }

  async function start(instanceId = instanceA) {
    const response = await post(
      endpoint("createPairing"),
      pairingFixture.createPairingRequest,
      route(instanceId),
    );
    expect(response.ok).toBe(true);
    expectCookie(response, cookiePolicy.claimCookie, cookiePolicy.pairingTtlSeconds);
    const pair = (await response.json()) as PairingSample;
    expect(pair.requestId).toMatch(/^pair_/);
    expect(pair.confirmCode).toMatch(/^\d{6}$/);
    expect(pair).toEqual({
      ...pairingFixture.createPairingResponse,
      requestId: pair.requestId,
      instanceId,
      confirmCode: pair.confirmCode,
      expiresAt: new Date(now + cookiePolicy.pairingTtlSeconds * 1000).toISOString(),
    });
    return { pair, browser: { Cookie: cookie(response) } };
  }

  function decide(requestId: string, status: string) {
    return post(`/gate/__dev/pairing/${requestId}/decide`, { status });
  }

  function control(state: string, instanceId = instanceA) {
    return post(`/gate/__dev/instance/${instanceId}/state`, { state });
  }

  async function grant(instanceId = instanceA) {
    const { pair, browser } = await start(instanceId);
    expect((await decide(pair.requestId, "approved")).ok).toBe(true);
    const claim = await post(endpoint("claimPairing", pair.requestId), undefined, browser);
    expect(claim.ok).toBe(true);
    return { Cookie: cookie(claim) };
  }

  async function expectAccess(
    instanceId: string,
    state: string,
    headers: Record<string, string> = {},
  ) {
    const response = await get(`${endpoint("access")}?${query(instanceId)}`, headers);
    expect(response.ok).toBe(true);
    const sample = pairingFixture.accessResponses.find((entry) => entry.state === state);
    expect(sample).toBeDefined();
    expect(await response.json()).toEqual({ ...sample, instanceId });
    return response;
  }

  async function expectStatus(
    pair: PairingSample,
    status: string,
    headers: Record<string, string>,
  ) {
    const response = await get(endpoint("pairingStatus", pair.requestId), headers);
    expect(response.ok).toBe(true);
    const sample = pairingFixture.pairingStatusSamples.find((entry) => entry.status === status);
    expect(sample).toBeDefined();
    expect(await response.json()).toEqual({ ...pair, status: sample?.status });
  }

  function upgrade(path: string, headers: Record<string, string> = {}) {
    return new Promise<{ response: IncomingMessage; socket?: Duplex }>((resolve, reject) => {
      const client = request(origin + path, {
        headers: { Connection: "Upgrade", Upgrade: "websocket", Origin: origin, ...headers },
      });
      client.once("error", reject);
      client.once("response", (response) => resolve({ response }));
      client.once("upgrade", (response, socket) => resolve({ response, socket }));
      client.end();
    });
  }

  it("pairs and claims once in the original browser", async () => {
    await expectAccess(instanceA, "unpaired");
    await expectAccess(instanceB, "unpaired");
    await expectAccess("pc-extra", "unpaired");
    const { pair, browser } = await start();
    const claimPath = endpoint("claimPairing", pair.requestId);
    await expectStatus(pair, "pending", browser);
    await expectHttpError(await get(endpoint("pairingStatus", pair.requestId)), "pairing_expired");
    await expectHttpError(await post(claimPath, undefined, browser), "pairing_expired");
    expect((await decide(pair.requestId, "approved")).ok).toBe(true);
    await expectStatus(pair, "approved", browser);
    await expectHttpError(await post(claimPath), "pairing_expired");
    const claim = await post(claimPath, undefined, browser);
    expectCookie(claim, cookiePolicy.grantPrefix + instanceA, cookiePolicy.grantMaxAgeSeconds);
    const result = await claim.json();
    expect(result.grantId).toMatch(/^grant_/);
    expect(result).toEqual({
      ...pairingFixture.claimPairingResponse,
      instanceId: instanceA,
      grantId: result.grantId,
    });
    await expectHttpError(await post(claimPath, undefined, browser), "pairing_expired");
    await expectAccess(instanceA, "authorized", { Cookie: cookie(claim) });
    await expectAccess(instanceB, "unpaired", { Cookie: cookie(claim) });
  });

  it("reports rejection, explicit expiry, offline and approval timeout", async () => {
    for (const status of ["rejected", "expired"]) {
      const { pair, browser } = await start();
      expect((await decide(pair.requestId, status)).ok).toBe(true);
      await expectStatus(pair, status, browser);
      await expectHttpError(
        await post(endpoint("claimPairing", pair.requestId), undefined, browser),
        "pairing_expired",
      );
    }
    const { pair, browser } = await start();
    expect((await control("offline")).ok).toBe(true);
    await expectStatus(pair, "offline", browser);
    await expectHttpError(
      await post(endpoint("createPairing"), pairingFixture.createPairingRequest, route(instanceA)),
      "instance_offline",
    );
    expect((await control("online")).ok).toBe(true);
    expect((await decide(pair.requestId, "approved")).ok).toBe(true);
    now += cookiePolicy.claimMemoryTtlSeconds * 1000;
    await expectStatus(pair, "expired", browser);
    await expectHttpError(
      await post(endpoint("claimPairing", pair.requestId), undefined, browser),
      "pairing_expired",
    );
    const pending = await start();
    now += cookiePolicy.pairingTtlSeconds * 1000;
    await expectStatus(pending.pair, "expired", pending.browser);
  });

  it("limits pending requests per instance and starts per IP", async () => {
    for (let attempt = 0; attempt < 5; attempt++) {
      await start();
    }
    const limited = await post(
      endpoint("createPairing"),
      pairingFixture.createPairingRequest,
      route(instanceA),
    );
    expect(Number(limited.headers.get("Retry-After"))).toBeGreaterThan(0);
    await expectHttpError(limited, "pairing_rate_limited");
    for (let attempt = 0; attempt < 5; attempt++) {
      const { pair } = await start(instanceB);
      expect((await decide(pair.requestId, "rejected")).ok).toBe(true);
    }
    const ipLimited = await post(
      endpoint("createPairing"),
      pairingFixture.createPairingRequest,
      route(instanceB),
    );
    expect(ipLimited.headers.get("Retry-After")).toBe("60");
    await expectHttpError(ipLimited, "pairing_rate_limited");
    now += 60_000;
    await start(instanceB);
  });

  it("rejects conflicting routes, invalid IDs, unknown instances and foreign origins", async () => {
    await expectHttpError(
      await get(`/api/test?${query(instanceA)}`, route(instanceB)),
      "invalid_instance_routing",
    );
    await expectHttpError(
      await get(`/api/test?${query(instanceA)}&${query(instanceA)}`),
      "invalid_instance_routing",
    );
    await expectHttpError(await get("/api/test?instance="), "invalid_instance_routing");
    await expectHttpError(await get("/api/test", route("bad")), "invalid_instance_routing");
    await expectHttpError(await get("/api/test", route("pc-unknown")), "instance_not_found");
    await expectHttpError(
      await post("/api/test", {}, { ...route(instanceA), Origin: "https://example.test" }),
      "origin_forbidden",
    );
    await expectHttpError(await get("/api/test", route(instanceA)), "grant_missing");
  });

  it("forwards authorized HTTP with the original body and non-routing query", async () => {
    const browser = await grant();
    const response = await post(
      `/api/test?tag=%2f&${query(instanceA)}&tag=one%20two`,
      { hello: "world" },
      {
        ...route(instanceA),
        ...browser,
        authorization: "Bearer browser",
        "X-Conflua-Session-Id": "untrusted",
      },
    );
    expect(response.status).toBe(200);
    expect(response.headers.has("set-cookie")).toBe(false);
    const result = await response.json();
    expect(result).toMatchObject({
      url: "/api/test?tag=%2f&tag=one%20two",
      method: "POST",
      body: '{"hello":"world"}',
    });
    for (const name of ["cookie", "authorization", "x-conflua-instance", "x-conflua-session-id"]) {
      expect(result.headers).not.toHaveProperty(name);
    }
    const image = await get(`/api/image?${query(instanceA)}`, browser);
    expect(image.headers.get("x-content-type-options")).toBe("nosniff");
    expect(image.headers.get("cache-control")).toContain("private");
    expect(await image.text()).toBe("image");
  });

  it("reports offline and revoked grants independently for each instance", async () => {
    const first = await grant();
    const second = await grant(instanceB);
    await expectHttpError(
      await get("/api/test", { ...route(instanceA), ...second }),
      "grant_missing",
    );
    await expectHttpError(
      await get("/api/test", {
        ...route(instanceA),
        Cookie: first.Cookie.replace(/=.+/, "=invalid"),
      }),
      "grant_revoked",
    );
    expect((await control("offline")).ok).toBe(true);
    await expectAccess(instanceA, "offline", first);
    await expectHttpError(
      await get("/api/test", { ...route(instanceA), ...first }),
      "instance_offline",
    );
    await expectAccess(instanceB, "authorized", second);
    expect((await control("online")).ok).toBe(true);
    expect((await control("revoke-all")).ok).toBe(true);
    await expectHttpError(
      await get("/api/test", { ...route(instanceA), ...first }),
      "grant_revoked",
    );
    const access = await expectAccess(instanceA, "revoked", first);
    expect(setCookie(access)).toContain(
      `${cookiePolicy.grantPrefix}${instanceA}=; Path=/; Max-Age=0`,
    );
    await expectAccess(instanceB, "authorized", second);
  });

  it("passes local HTTP and WebSocket traffic through as-is", async () => {
    const headers = {
      Cookie: "local=value",
      Authorization: "Bearer local",
      "X-Conflua-Session-Id": "local",
    };
    const response = await post(
      "/api/test?passthrough=%20",
      { original: true },
      { ...headers, Origin: "https://example.test" },
    );
    expect(setCookie(response)).toBe("upstream=kept-only-locally");
    expect(await response.json()).toMatchObject({
      url: "/api/test?passthrough=%20",
      method: "POST",
      body: '{"original":true}',
      headers: {
        cookie: "local=value",
        authorization: "Bearer local",
        "x-conflua-session-id": "local",
      },
    });
    const local = await upgrade("/api/ws?value=%2f", headers);
    try {
      expect(local.response.statusCode).toBe(101);
      expect(upgrades[0].url).toBe("/api/ws?value=%2f");
      expect(upgrades[0].headers.cookie).toBe("local=value");
    } finally {
      local.socket?.destroy();
    }
  });

  it("validates remote WebSocket upgrades before proxying and closes them on revocation", async () => {
    const denied = await upgrade(`/api/ws?${query(instanceA)}`);
    expectError(
      denied.response.statusCode ?? 0,
      denied.response.headers["content-type"] ?? null,
      String(denied.response.headers[errorFixture.requestIdHeader.toLowerCase()] ?? ""),
      JSON.parse(await readBody(denied.response)),
      "grant_missing",
    );
    expect(upgrades).toHaveLength(0);
    const browser = await grant();
    const connected = await upgrade(`/api/ws?${query(instanceA)}&value=%2f`, browser);
    try {
      expect(connected.response.statusCode).toBe(101);
      expect(connected.socket).toBeDefined();
      expect(upgrades[0].url).toBe("/api/ws?value=%2f");
      expect(upgrades[0].headers.cookie).toBeUndefined();
      const closed = once(connected.socket!, "close");
      expect((await control("revoke-all")).ok).toBe(true);
      await closed;
    } finally {
      connected.socket?.destroy();
    }
  });

  it("wraps remote upstream failures in the frozen error contract", async () => {
    const browser = await grant();
    upstream.close();
    await once(upstream, "close");
    await expectHttpError(
      await get("/api/test", { ...route(instanceA), ...browser }),
      "upstream_timeout",
    );
  });
});
