import { fileURLToPath, URL } from "node:url";

import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vite";
import type { InlineConfig } from "vitest";

const config = {
  plugins: [vue()],
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url)),
    },
  },
  test: {
    environment: "node",
    globals: true,
    testTimeout: 15_000,
    hookTimeout: 15_000,
  } satisfies InlineConfig,
};

export default defineConfig(config);
