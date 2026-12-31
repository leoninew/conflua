import { fileURLToPath, URL } from "node:url";

import tailwindcss from "@tailwindcss/vite";
import vue from "@vitejs/plugin-vue";
import { defineConfig, loadEnv } from "vite";

import { DEFAULT_API_PROXY_TARGET, resolveViteApiProxyTarget } from "./scripts/viteApiProxyTarget";

const workspaceRoot = fileURLToPath(new URL("..", import.meta.url));

export default defineConfig(async ({ command, mode, isPreview }) => {
  const env = loadEnv(mode, workspaceRoot, "VITE_");
  const dev = command === "serve" && !isPreview;
  const plugins = [tailwindcss(), vue()];
  if (dev) {
    const { createViteRemoteGateMock } = await import(
      new URL("./scripts/viteRemoteGateMock.ts", import.meta.url).href
    );
    plugins.push(
      createViteRemoteGateMock(env.VITE_REMOTE_GATE_INSTANCES, undefined, {
        autoDetect: env.VITE_REMOTE_GATE_MOCK === "1",
      }),
    );
  }
  const logLevel =
    (["info", "warn", "error", "silent"] as const).find((level) => level === env.VITE_LOG_LEVEL) ??
    "info";

  const buildTime = new Date().toISOString();
  const apiProxyTarget = dev
    ? resolveViteApiProxyTarget({ configuredTarget: env.VITE_API_PROXY_TARGET })
    : DEFAULT_API_PROXY_TARGET;

  return {
    base: command === "build" ? "/static/" : "/",
    define: {
      __APP_BUILD_TIME__: JSON.stringify(buildTime),
    },
    envDir: workspaceRoot,
    logLevel,
    plugins,
    server: {
      host: (dev && env.VITE_DEV_HOST) || "localhost",
      port: dev && env.VITE_DEV_PORT ? Number(env.VITE_DEV_PORT) : 9080,
      strictPort: true,
      proxy: {
        "/api": {
          target: apiProxyTarget,
          ws: true,
        },
        "/local": {
          target: apiProxyTarget,
          ws: true,
        },
      },
    },
    resolve: {
      alias: {
        "@": fileURLToPath(new URL("./src", import.meta.url)),
      },
    },
  };
});
