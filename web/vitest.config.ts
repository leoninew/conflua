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
    testTransformMode: {
      web: [
        "**/{AppMenu,ClientSettingsPage,MessageTimeline,PairingView,InstancePickerView,RemoteGatewaysCard,DesktopPeerSwitcher,RoomSwitcher,SettingsPage}.test.ts",
      ],
    },
    globals: true,
  } satisfies InlineConfig,
};

export default defineConfig(config);
