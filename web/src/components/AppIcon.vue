<template>
  <component
    :is="icons[name]"
    :size="20"
    :stroke-width="1.7"
    aria-hidden="true"
    focusable="false"
  />
</template>

<script setup lang="ts">
  import {
    AtSign,
    ArrowRight,
    BookOpen,
    Bot,
    Check,
    ChevronDown,
    ChevronRight,
    CircleStop,
    CornerDownLeft,
    Copy,
    Ellipsis,
    Eraser,
    Folder,
    FolderOpen,
    FolderPlus,
    GripVertical,
    Hash,
    Info,
    Languages,
    Maximize2,
    MessagesSquare,
    Minimize2,
    Monitor,
    Moon,
    PanelLeftClose,
    PanelLeftOpen,
    PanelRightClose,
    PanelRightOpen,
    Pencil,
    Plus,
    Plug,
    RefreshCw,
    Reply,
    Search,
    Settings,
    Sparkles,
    Sun,
    Terminal,
    Trash2,
    UserRound,
    Waypoints,
    X,
  } from "@lucide/vue";

  import { AntigravityBrandIcon, CodexBrandIcon, GrokBrandIcon } from "@/components/BrandIcons";

  defineProps<{ name: keyof typeof icons }>();

  const icons = {
    antigravity: AntigravityBrandIcon,
    "chevron-down": ChevronDown,
    arrow: ArrowRight,
    at: AtSign,
    "book-open": BookOpen,
    bot: Bot,
    chat: MessagesSquare,
    check: Check,
    chevron: ChevronRight,
    close: X,
    codex: CodexBrandIcon,
    copy: Copy,
    enter: CornerDownLeft,
    more: Ellipsis,
    edit: Pencil,
    eraser: Eraser,
    folder: Folder,
    "folder-open": FolderOpen,
    "folder-plus": FolderPlus,
    grip: GripVertical,
    grok: GrokBrandIcon,
    hash: Hash,
    info: Info,
    language: Languages,
    maximize: Maximize2,
    minimize: Minimize2,
    monitor: Monitor,
    moon: Moon,
    "panel-left-close": PanelLeftClose,
    "panel-left-open": PanelLeftOpen,
    "panel-right-close": PanelRightClose,
    "panel-right-open": PanelRightOpen,
    plus: Plus,
    plug: Plug,
    refresh: RefreshCw,
    relay: Waypoints,
    reply: Reply,
    search: Search,
    settings: Settings,
    skill: Sparkles,
    stop: CircleStop,
    sun: Sun,
    terminal: Terminal,
    trash: Trash2,
    user: UserRound,
  };
</script>
