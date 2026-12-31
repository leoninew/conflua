import { createHash, randomBytes, randomInt, randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { STATUS_CODES } from "node:http";
import type { ClientRequest, IncomingMessage, ServerResponse } from "node:http";
import type { Duplex } from "node:stream";
import type { TLSSocket } from "node:tls";
import type { Plugin } from "vite";

type ErrorFixture = {
  httpStatus: number;
  body: { code: string; error: string };
};

const protocol = JSON.parse(
  readFileSync(
    new URL("../../crates/conflua-protocol/fixtures/v1/errors.json", import.meta.url),
    "utf8",
  ),
) as {
  contentType: string;
  requestIdHeader: string;
  deviceHeader: string;
  deviceQueryParam: string;
  serverDeviceIdPattern: string;
  errors: ErrorFixture[];
};
const { cookiePolicy } = JSON.parse(
  readFileSync(
    new URL("../../crates/conflua-protocol/fixtures/v1/pairing.json", import.meta.url),
    "utf8",
  ),
) as {
  cookiePolicy: {
    grantPrefix: string;
    claimCookie: string;
    sameSite: string;
    httpOnly: boolean;
    secure: boolean;
    path: string;
    grantMaxAgeSeconds: number;
    pairingTtlSeconds: number;
    claimMemoryTtlSeconds: number;
  };
};
const serverDeviceIdPattern = new RegExp(protocol.serverDeviceIdPattern);
const deviceHeader = protocol.deviceHeader.toLowerCase();
const errors = new Map(protocol.errors.map((entry) => [entry.body.code, entry]));
const pairingWindowMs = 60_000;
const pairingsPerIp = 10;
const pendingPerInstance = 5;
const proxyTimeoutMs = 30_000;

type Decision = "approved" | "rejected" | "expired";
type PairingStatus = "pending" | Decision | "offline";

type Pairing = {
  requestId: string;
  serverDeviceId: string;
  confirmCode: string;
  expiresAt: number;
  claimSecret: string;
  status: "pending" | Decision;
  claimExpiresAt: number;
};

type Instance = {
  online: boolean;
  grants: Map<string, number>;
  sockets: Set<Duplex>;
};

type MockConnectionStatus =
  "disabled" | "disconnected" | "connecting" | "connected" | "auth_error" | "error";

type MockGateway = {
  id: string;
  label: string;
  url: string;
  enabled: boolean;
  connectionStatus: MockConnectionStatus;
  lastError: string | null;
  connectedAt: string | null;
};

const MOCK_CONNECTION_STATUSES = new Set<MockConnectionStatus>([
  "disabled",
  "disconnected",
  "connecting",
  "connected",
  "auth_error",
  "error",
]);

function fail(code: string, headers: Record<string, string> = {}) {
  const fixture = errors.get(code);
  if (!fixture) {
    throw new Error(`Unknown Gate mock error: ${code}`);
  }
  const requestId = `req-${randomUUID()}`;
  return {
    status: fixture.httpStatus,
    headers: {
      "Content-Type": protocol.contentType,
      "Cache-Control": "no-store",
      [protocol.requestIdHeader]: requestId,
      ...headers,
    },
    body: JSON.stringify({ ...fixture.body, requestId }),
  };
}

function sendError(response: ServerResponse, code: string, headers?: Record<string, string>) {
  const error = fail(code, headers);
  response.writeHead(error.status, error.headers).end(error.body);
}

function sendJson(
  response: ServerResponse,
  body: Record<string, unknown>,
  cookie?: string,
  status = 200,
) {
  response
    .writeHead(status, {
      "Content-Type": protocol.contentType,
      "Cache-Control": "no-store",
      ...(cookie ? { "Set-Cookie": cookie } : {}),
    })
    .end(JSON.stringify(body));
}

function scheme(request: IncomingMessage) {
  return (request.socket as TLSSocket).encrypted ? "https" : "http";
}

function sameOrigin(request: IncomingMessage) {
  return request.headers.origin === `${scheme(request)}://${request.headers.host}`;
}

function cookieHeader(request: IncomingMessage, name: string, value: string, maxAge: number) {
  return [
    `${name}=${value}`,
    `Path=${cookiePolicy.path}`,
    `Max-Age=${maxAge}`,
    cookiePolicy.httpOnly ? "HttpOnly" : "",
    `SameSite=${cookiePolicy.sameSite}`,
    cookiePolicy.secure && scheme(request) === "https" ? "Secure" : "",
  ]
    .filter(Boolean)
    .join("; ");
}

function readCookie(request: IncomingMessage, name: string) {
  return request.headers.cookie
    ?.split(";")
    .map((part) => part.trim())
    .find((part) => part.startsWith(`${name}=`))
    ?.slice(name.length + 1);
}

function parseTarget(request: IncomingMessage) {
  const path = request.url ?? "";
  const queryStart = path.indexOf("?");
  const pathname = queryStart < 0 ? path : path.slice(0, queryStart);
  const search = queryStart < 0 ? "" : path.slice(queryStart + 1);
  const queryIds = new URLSearchParams(search).getAll(protocol.deviceQueryParam);
  const header = request.headers[deviceHeader];
  const serverDeviceId = header ?? queryIds[0];
  const invalid =
    queryIds.length > 1 ||
    (header !== undefined && queryIds.length > 0 && header !== queryIds[0]) ||
    (serverDeviceId !== undefined &&
      (typeof serverDeviceId !== "string" || !serverDeviceIdPattern.test(serverDeviceId)));
  return {
    pathname,
    search,
    serverDeviceId: typeof serverDeviceId === "string" ? serverDeviceId : undefined,
    invalid,
  };
}

function isApi(pathname: string) {
  return pathname === "/api" || pathname.startsWith("/api/");
}

function stripRemoteRouting(request: IncomingMessage, target: ReturnType<typeof parseTarget>) {
  const query = target.search
    .split("&")
    .filter((part) => !new URLSearchParams(part).has(protocol.deviceQueryParam))
    .join("&");
  request.url = query ? `${target.pathname}?${query}` : target.pathname;
  for (const name of Object.keys(request.headers)) {
    if (name === "cookie" || name === "authorization" || name.startsWith("x-conflua-")) {
      delete request.headers[name];
    }
  }
}

function digest(token: string) {
  return createHash("sha256").update(token).digest("hex");
}

async function readJson(request: IncomingMessage): Promise<Record<string, unknown> | undefined> {
  const chunks: Buffer[] = [];
  let size = 0;
  try {
    for await (const chunk of request.iterator({ destroyOnReturn: false })) {
      const buffer = Buffer.from(chunk);
      size += buffer.length;
      if (size > 256 * 1024) {
        request.resume();
        return;
      }
      chunks.push(buffer);
    }
    const body: unknown = JSON.parse(Buffer.concat(chunks).toString("utf8") || "{}");
    if (body && typeof body === "object" && !Array.isArray(body)) {
      return body as Record<string, unknown>;
    }
  } catch {
    return;
  }
}

export function createViteRemoteGateMock(
  serverDeviceIds = "",
  now = Date.now,
  options: { autoDetect?: boolean; mockLocalRemoteAccess?: boolean } = {},
): Plugin {
  const autoDetect = options.autoDetect ?? false;
  const mockLocalRemoteAccess =
    options.mockLocalRemoteAccess ?? process.env.VITE_REMOTE_ACCESS_MOCK === "1";
  const ids = new Set([
    "pc-a",
    "pc-b",
    ...serverDeviceIds
      .split(",")
      .map((id) => id.trim())
      .filter(Boolean),
  ]);
  const instances = new Map<string, Instance>();
  for (const id of ids) {
    if (!serverDeviceIdPattern.test(id)) {
      throw new Error(`Invalid VITE_REMOTE_GATE_INSTANCES entry: ${id}`);
    }
    instances.set(id, { online: true, grants: new Map(), sockets: new Set() });
  }
  const pairings = new Map<string, Pairing>();
  const startsByIp = new Map<string, number[]>();
  const remoteRequests = new WeakSet<IncomingMessage>();
  const localServerDeviceId = [...ids][0] ?? "pc-a";
  const mockGateways: MockGateway[] = [
    {
      id: "gw_default",
      label: "Default Gate",
      url: "https://conflua.preflite.cn",
      enabled: true,
      connectionStatus: "connected",
      lastError: null,
      connectedAt: new Date(now()).toISOString(),
    },
    {
      id: "gw_corp",
      label: "Corp Gate",
      url: "https://gate.corp.example",
      enabled: false,
      connectionStatus: "disabled",
      lastError: null,
      connectedAt: null,
    },
  ];

  function buildGatewayPairingUrl(gateway: MockGateway): string | null {
    if (!gateway.enabled || !localServerDeviceId) {
      return null;
    }
    const base = gateway.url.replace(/\/+$/, "");
    return `${base}/remote/pair?device=${encodeURIComponent(localServerDeviceId)}`;
  }

  function summarizeGatewaysStatus(): {
    status: MockConnectionStatus;
    lastError: string | null;
    connectedAt: string | null;
  } {
    const enabled = mockGateways.filter((gw) => gw.enabled);
    if (enabled.length === 0) {
      return { status: "disabled", lastError: null, connectedAt: null };
    }
    const connected = enabled.find((gw) => gw.connectionStatus === "connected");
    if (connected) {
      return { status: "connected", lastError: null, connectedAt: connected.connectedAt };
    }
    const priority: MockConnectionStatus[] = [
      "connecting",
      "auth_error",
      "error",
      "disconnected",
      "disabled",
    ];
    for (const candidate of priority) {
      const matched = enabled.find((gw) => gw.connectionStatus === candidate);
      if (matched) {
        return {
          status: matched.connectionStatus,
          lastError: matched.lastError,
          connectedAt: matched.connectedAt,
        };
      }
    }
    return { status: "disconnected", lastError: null, connectedAt: null };
  }

  function localRemoteAccessSnapshot() {
    const primary = mockGateways.find((gw) => gw.enabled) ?? null;
    const summary = summarizeGatewaysStatus();
    return {
      lan: {
        enabled: false,
        port: 9082,
        status: "disabled",
        lastError: null,
        selectedHost: null,
        enabledInterfaces: [],
        addresses: [],
        pairingUrl: null,
      },
      config: {
        enabled: primary !== null,
        gateUrl: primary?.url ?? "",
        serverDeviceId: localServerDeviceId,
        hasDeviceSecret: true,
        pairingUrl: primary ? buildGatewayPairingUrl(primary) : null,
      },
      gateways: mockGateways.map((gw) => ({
        id: gw.id,
        label: gw.label,
        url: gw.url,
        enabled: gw.enabled,
        connectionStatus: gw.connectionStatus,
        lastError: gw.lastError,
        connectedAt: gw.connectedAt,
        pairingUrl: buildGatewayPairingUrl(gw),
      })),
      connectionStatus: summary.status,
      lastError: summary.lastError,
      connectedAt: summary.connectedAt,
      pendingPairings: [],
      grants: [],
    };
  }

  async function handleLocalRemoteAccess(
    request: IncomingMessage,
    response: ServerResponse,
    pathname: string,
  ) {
    const method = request.method ?? "GET";
    if (method === "GET" && pathname === "/local/remote-access/state") {
      return sendJson(response, localRemoteAccessSnapshot());
    }
    if (method === "POST" && pathname === "/local/remote-access/enabled") {
      const body = await readJson(request);
      if (!body || typeof body.enabled !== "boolean") {
        return sendJson(response, { detail: "Invalid enabled payload." }, undefined, 400);
      }
      if (!body.enabled) {
        for (const gw of mockGateways) {
          gw.enabled = false;
          gw.connectionStatus = "disabled";
          gw.lastError = null;
          gw.connectedAt = null;
        }
      } else if (!mockGateways.some((gw) => gw.enabled) && mockGateways.length > 0) {
        const first = mockGateways[0];
        first.enabled = true;
        first.connectionStatus = "connected";
        first.lastError = null;
        first.connectedAt = new Date(now()).toISOString();
      }
      return sendJson(response, localRemoteAccessSnapshot());
    }
    if (method === "POST" && pathname === "/local/remote-access/gateways") {
      const body = await readJson(request);
      const rawUrl = typeof body?.url === "string" ? body.url.trim().replace(/\/+$/, "") : "";
      if (!rawUrl) {
        return sendJson(response, { detail: "Gateway URL is required." }, undefined, 400);
      }
      const activate = body?.activate === true;
      const rawLabel = typeof body?.label === "string" ? body.label.trim() : "";
      const next: MockGateway = {
        id: `gw_${randomUUID().slice(0, 8)}`,
        label: rawLabel || rawUrl,
        url: rawUrl,
        enabled: activate,
        connectionStatus: activate ? "connected" : "disabled",
        lastError: null,
        connectedAt: activate ? new Date(now()).toISOString() : null,
      };
      mockGateways.push(next);
      return sendJson(response, localRemoteAccessSnapshot());
    }
    const selectMatch = /^\/local\/remote-access\/gateways\/([^/]+)\/select$/.exec(pathname);
    if (method === "POST" && selectMatch) {
      const gatewayId = decodeURIComponent(selectMatch[1]);
      const gw = mockGateways.find((item) => item.id === gatewayId);
      if (!gw) {
        return sendJson(response, { detail: "Gateway not found." }, undefined, 404);
      }
      gw.enabled = true;
      gw.connectionStatus = "connected";
      gw.lastError = null;
      gw.connectedAt = new Date(now()).toISOString();
      return sendJson(response, localRemoteAccessSnapshot());
    }
    const itemMatch = /^\/local\/remote-access\/gateways\/([^/]+)$/.exec(pathname);
    if (itemMatch && (method === "PATCH" || method === "DELETE")) {
      const gatewayId = decodeURIComponent(itemMatch[1]);
      const index = mockGateways.findIndex((item) => item.id === gatewayId);
      if (index < 0) {
        return sendJson(response, { detail: "Gateway not found." }, undefined, 404);
      }
      const gw = mockGateways[index];
      if (method === "DELETE") {
        if (gw.enabled) {
          return sendJson(
            response,
            { detail: "Disable the gateway before deleting it." },
            undefined,
            409,
          );
        }
        mockGateways.splice(index, 1);
        return sendJson(response, localRemoteAccessSnapshot());
      }
      const body = await readJson(request);
      if (!body) {
        return sendJson(response, { detail: "Invalid update payload." }, undefined, 400);
      }
      if (typeof body.label === "string" && body.label.trim()) {
        gw.label = body.label.trim();
      }
      if (typeof body.url === "string" && body.url.trim()) {
        gw.url = body.url.trim().replace(/\/+$/, "");
      }
      if (typeof body.enabled === "boolean") {
        gw.enabled = body.enabled;
        gw.connectionStatus = body.enabled ? "connected" : "disabled";
        gw.lastError = null;
        gw.connectedAt = body.enabled ? new Date(now()).toISOString() : null;
      }
      return sendJson(response, localRemoteAccessSnapshot());
    }
    return sendJson(response, { detail: "Not found." }, undefined, 404);
  }

  function grantState(request: IncomingMessage, serverDeviceId: string, instance: Instance) {
    const token = readCookie(request, cookiePolicy.grantPrefix + serverDeviceId);
    if (token === undefined) {
      return "unpaired";
    }
    const key = digest(token);
    if ((instance.grants.get(key) ?? 0) > now()) {
      return "authorized";
    }
    instance.grants.delete(key);
    return "revoked";
  }

  function authorizeApi(
    request: IncomingMessage,
    target: ReturnType<typeof parseTarget>,
    ws = false,
  ) {
    if (target.invalid) {
      return "invalid_device_routing";
    }
    if (!target.serverDeviceId) {
      return;
    }
    if (/(?:%2f|%5c|%00|\\)|(?:^|\/)(?:\.|%2e){2}(?:\/|$)/i.test(target.pathname)) {
      return "invalid_device_routing";
    }
    if (
      (ws || !["GET", "HEAD", "OPTIONS"].includes(request.method ?? "")) &&
      !sameOrigin(request)
    ) {
      return "origin_forbidden";
    }
    const instance = instances.get(target.serverDeviceId);
    if (!instance) {
      return "device_not_found";
    }
    const state = grantState(request, target.serverDeviceId, instance);
    if (state === "unpaired") {
      return "grant_missing";
    }
    if (state === "revoked") {
      return "grant_revoked";
    }
    if (!instance.online) {
      return "device_offline";
    }
    remoteRequests.add(request);
    stripRemoteRouting(request, target);
  }

  function pairingStatus(pair: Pairing): PairingStatus {
    if (pair.expiresAt <= now() || (pair.status === "approved" && pair.claimExpiresAt <= now())) {
      return "expired";
    }
    if (!instances.get(pair.serverDeviceId)?.online && pair.status !== "expired") {
      return "offline";
    }
    return pair.status;
  }

  function pairingResponse(pair: Pairing) {
    return {
      requestId: pair.requestId,
      serverDeviceId: pair.serverDeviceId,
      confirmCode: pair.confirmCode,
      status: pairingStatus(pair),
      expiresAt: new Date(pair.expiresAt).toISOString(),
    };
  }

  function retryAfter(request: IncomingMessage, serverDeviceId: string) {
    const time = now();
    const ip = request.socket.remoteAddress ?? "unknown";
    for (const [key, starts] of startsByIp) {
      if (starts.at(-1)! <= time - pairingWindowMs) {
        startsByIp.delete(key);
      }
    }
    const starts = (startsByIp.get(ip) ?? []).filter((start) => start > time - pairingWindowMs);
    if (starts.length >= pairingsPerIp) {
      return Math.ceil((starts[0] + pairingWindowMs - time) / 1000);
    }
    const pending = [];
    for (const [id, pair] of pairings) {
      if (pair.expiresAt + pairingWindowMs <= time) {
        pairings.delete(id);
      } else if (pair.serverDeviceId === serverDeviceId && pairingStatus(pair) === "pending") {
        pending.push(pair.expiresAt);
      }
    }
    if (pending.length >= pendingPerInstance) {
      return Math.ceil((Math.min(...pending) - time) / 1000);
    }
    startsByIp.set(ip, [...starts, time]);
  }

  async function handleGate(request: IncomingMessage, response: ServerResponse) {
    const { pathname, serverDeviceId, invalid } = parseTarget(request);
    const method = request.method;
    const isDevControl = pathname.startsWith("/gate/__dev/");
    if (
      method === "POST" &&
      (!isDevControl || request.headers.origin !== undefined) &&
      !sameOrigin(request)
    ) {
      return sendError(response, "origin_forbidden");
    }
    if (invalid) {
      return sendError(response, "invalid_device_routing");
    }

    if (pathname === "/gate/access" || pathname === "/gate/pairing") {
      if (!serverDeviceId) {
        if (method === "GET" && pathname === "/gate/access" && !autoDetect) {
          return sendJson(response, { mode: "local" });
        }
        return sendError(response, "invalid_device_routing");
      }
      const instance = instances.get(serverDeviceId);
      if (!instance) {
        return sendError(response, "device_not_found");
      }
      if (method === "GET" && pathname === "/gate/access") {
        const state = grantState(request, serverDeviceId, instance);
        const clear = cookieHeader(request, cookiePolicy.grantPrefix + serverDeviceId, "", 0);
        return sendJson(
          response,
          { state: instance.online ? state : "offline", serverDeviceId },
          state === "revoked" ? clear : undefined,
        );
      }
      if (method === "POST" && pathname === "/gate/pairing") {
        const body = await readJson(request);
        if (!body || (body.deviceLabel !== undefined && typeof body.deviceLabel !== "string")) {
          return sendError(response, "invalid_device_routing");
        }
        if (!instance.online) {
          return sendError(response, "device_offline");
        }
        const retry = retryAfter(request, serverDeviceId);
        if (retry !== undefined) {
          return sendError(response, "pairing_rate_limited", { "Retry-After": String(retry) });
        }
        const pair: Pairing = {
          requestId: `pair_${randomUUID()}`,
          serverDeviceId,
          confirmCode: String(randomInt(1_000_000)).padStart(6, "0"),
          expiresAt: now() + cookiePolicy.pairingTtlSeconds * 1000,
          claimSecret: randomBytes(32).toString("hex"),
          status: "pending",
          claimExpiresAt: 0,
        };
        pairings.set(pair.requestId, pair);
        const cookie = cookieHeader(
          request,
          cookiePolicy.claimCookie,
          pair.claimSecret,
          cookiePolicy.pairingTtlSeconds,
        );
        return sendJson(response, pairingResponse(pair), cookie);
      }
    }

    const candidate = /^\/gate\/pairing\/([^/]+)(\/claim)?$/.exec(pathname);
    if (candidate && (candidate[2] ? method === "POST" : method === "GET")) {
      const pair = pairings.get(candidate[1]);
      if (!pair || pair.claimSecret !== readCookie(request, cookiePolicy.claimCookie)) {
        return sendError(response, "pairing_expired");
      }
      if (serverDeviceId && serverDeviceId !== pair.serverDeviceId) {
        return sendError(response, "invalid_device_routing");
      }
      if (method === "GET") {
        return sendJson(response, pairingResponse(pair));
      }
      const status = pairingStatus(pair);
      const instance = instances.get(pair.serverDeviceId);
      if (status === "offline") {
        return sendError(response, "device_offline");
      }
      if (status !== "approved" || !instance) {
        return sendError(response, "pairing_expired");
      }
      const token = randomBytes(32).toString("hex");
      instance.grants.set(digest(token), now() + cookiePolicy.grantMaxAgeSeconds * 1000);
      pairings.delete(pair.requestId);
      const cookie = cookieHeader(
        request,
        cookiePolicy.grantPrefix + pair.serverDeviceId,
        token,
        cookiePolicy.grantMaxAgeSeconds,
      );
      return sendJson(
        response,
        {
          status: "claimed",
          serverDeviceId: pair.serverDeviceId,
          grantId: `grant_${randomUUID()}`,
        },
        cookie,
      );
    }

    const decision = /^\/gate\/__dev\/pairing\/([^/]+)\/decide$/.exec(pathname);
    if (method === "POST" && decision) {
      const body = await readJson(request);
      const status = body?.status;
      if (status !== "approved" && status !== "rejected" && status !== "expired") {
        return sendError(response, "invalid_device_routing");
      }
      const pair = pairings.get(decision[1]);
      if (!pair || pairingStatus(pair) !== "pending") {
        return sendError(response, "pairing_expired");
      }
      pair.status = status;
      pair.claimExpiresAt = now() + cookiePolicy.claimMemoryTtlSeconds * 1000;
      return sendJson(response, pairingResponse(pair));
    }

    const stateControl = /^\/gate\/__dev\/instance\/([^/]+)\/state$/.exec(pathname);
    if (method === "POST" && stateControl) {
      const id = stateControl[1];
      const instance = instances.get(id);
      if (!instance) {
        return sendError(response, "device_not_found");
      }
      const body = await readJson(request);
      const state = body?.state;
      if (state !== "online" && state !== "offline" && state !== "revoke-all") {
        return sendError(response, "invalid_device_routing");
      }
      if (state === "revoke-all") {
        instance.grants.clear();
      } else {
        instance.online = state === "online";
      }
      if (state !== "online") {
        for (const socket of instance.sockets) {
          socket.destroy();
        }
      }
      return sendJson(response, { serverDeviceId: id, state });
    }
    const gatewayControl = /^\/gate\/__dev\/gateway\/([^/]+)\/state$/.exec(pathname);
    if (method === "POST" && gatewayControl) {
      const gatewayId = decodeURIComponent(gatewayControl[1]);
      const gw = mockGateways.find((item) => item.id === gatewayId);
      if (!gw) {
        return sendError(response, "device_not_found");
      }
      const body = await readJson(request);
      const nextStatus = body?.connectionStatus;
      if (
        typeof nextStatus !== "string" ||
        !MOCK_CONNECTION_STATUSES.has(nextStatus as MockConnectionStatus)
      ) {
        return sendError(response, "invalid_device_routing");
      }
      gw.connectionStatus = nextStatus as MockConnectionStatus;
      gw.enabled = nextStatus !== "disabled";
      gw.lastError = typeof body?.lastError === "string" ? body.lastError : null;
      gw.connectedAt = nextStatus === "connected" ? new Date(now()).toISOString() : null;
      return sendJson(response, { gateway: gw });
    }
    sendError(response, "invalid_device_routing");
  }

  function endUpgrade(socket: Duplex, code: string) {
    const { status, headers, body } = fail(code);
    const fields = Object.entries({
      ...headers,
      Connection: "close",
      "Content-Length": Buffer.byteLength(body),
    });
    socket.end(
      `HTTP/1.1 ${status} ${STATUS_CODES[status]}\r\n${fields.map(([key, value]) => `${key}: ${value}\r\n`).join("")}\r\n${body}`,
    );
  }

  return {
    name: "conflua-remote-gate-mock",
    apply: "serve",
    config() {
      return {
        server: {
          proxy: {
            "/api": {
              configure(proxy) {
                function setTimeout(request: IncomingMessage, upstream: ClientRequest) {
                  if (remoteRequests.has(request)) {
                    upstream.setTimeout(proxyTimeoutMs, () => upstream.destroy());
                  }
                }
                proxy.on("proxyReq", (upstream, request) => setTimeout(request, upstream));
                proxy.on("proxyReqWs", (upstream, request) => setTimeout(request, upstream));
                proxy.on("proxyRes", (upstream, request) => {
                  if (remoteRequests.has(request)) {
                    delete upstream.headers["set-cookie"];
                    if (upstream.headers["content-type"]?.startsWith("image/")) {
                      upstream.headers["x-content-type-options"] = "nosniff";
                      upstream.headers["cache-control"] = "private, max-age=0, must-revalidate";
                    }
                  }
                });
                proxy.on("error", (_error, request, response: ServerResponse | Duplex) => {
                  if (!response || !remoteRequests.has(request)) {
                    return;
                  }
                  if ("writeHead" in response) {
                    if (!response.headersSent && !response.writableEnded) {
                      sendError(response, "upstream_timeout");
                    }
                  } else if (!response.destroyed && !response.writableEnded) {
                    endUpgrade(response, "upstream_timeout");
                  }
                });
              },
            },
          },
        },
      };
    },
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        const target = parseTarget(request);
        if (request.method === "GET" && target.pathname === "/lan/access") {
          sendJson(response, { mode: "local" });
          return;
        }
        if (mockLocalRemoteAccess && target.pathname.startsWith("/local/remote-access")) {
          void handleLocalRemoteAccess(request, response, target.pathname).catch(next);
          return;
        }
        if (target.pathname.startsWith("/gate/")) {
          void handleGate(request, response).catch(next);
          return;
        }
        if (isApi(target.pathname)) {
          const error = authorizeApi(request, target);
          if (error) {
            sendError(response, error);
            return;
          }
        }
        next();
      });
      server.httpServer?.prependListener("upgrade", (request, socket) => {
        const target = parseTarget(request);
        if (!isApi(target.pathname)) {
          return;
        }
        const error = authorizeApi(request, target, true);
        if (error) {
          request.url = "";
          endUpgrade(socket, error);
          return;
        }
        const instance = target.serverDeviceId && instances.get(target.serverDeviceId);
        if (instance) {
          instance.sockets.add(socket);
          socket.once("close", () => instance.sockets.delete(socket));
        }
      });
    },
  };
}
