import { createRouter, createWebHistory, type RouteRecordRaw } from "vue-router";

import RoomPage from "@/domains/room/RoomPage.vue";
import SettingsPage from "@/domains/settings/SettingsPage.vue";

const routes: RouteRecordRaw[] = [
  {
    path: "/preferences",
    name: "preferences",
    component: SettingsPage,
  },
  {
    path: "/",
    name: "room",
    component: RoomPage,
  },
  {
    path: "/room/:roomId",
    name: "room-entry",
    component: RoomPage,
    props: true,
  },
  {
    path: "/channel/:channelId",
    name: "channel",
    component: RoomPage,
    props: true,
  },
];

export const router = createRouter({
  history: createWebHistory(import.meta.env.BASE_URL),
  routes,
});
