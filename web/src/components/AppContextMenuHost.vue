<template>
  <Teleport to="body">
    <template v-if="state.open">
      <div
        ref="menuRef"
        data-context-menu-host="true"
        role="menu"
        tabindex="-1"
        class="room-switcher-menu context-menu-surface"
        :aria-label="resolvedAriaLabel"
        :style="menuStyle"
        @contextmenu.prevent.stop
        @pointerdown.stop
      >
        <template v-for="(item, index) in state.items" :key="itemKey(item, index)">
          <hr v-if="item.kind === 'separator'" class="context-menu-separator" role="separator" />
          <button
            v-else-if="item.kind === 'submenu'"
            :ref="(el) => setRootItemRef(index, el)"
            type="button"
            class="room-menu-action context-menu-item"
            role="menuitem"
            aria-haspopup="menu"
            :aria-expanded="openSubmenuIndex === index ? 'true' : 'false'"
            :aria-disabled="isItemDisabled(item) ? 'true' : undefined"
            :disabled="isItemDisabled(item)"
            :data-highlighted="activeIndex === index ? '' : undefined"
            :data-disabled="isItemDisabled(item) ? '' : undefined"
            :data-submenu-open="openSubmenuIndex === index ? 'true' : undefined"
            :data-menu-item-id="item.id"
            tabindex="-1"
            @pointerenter="handleRootItemPointerEnter(index, item)"
            @mousedown.prevent
            @click="handleSubmenuTriggerClick(index, item)"
          >
            <span v-if="hasRootLeadingSlot" class="context-menu-item-leading" aria-hidden="true">
              <AppIcon v-if="item.icon" :name="item.icon" />
            </span>
            <span class="context-menu-item-label">{{ item.label }}</span>
            <AppIcon name="chevron" class="context-menu-item-chevron" aria-hidden="true" />
          </button>
          <button
            v-else
            :ref="(el) => setRootItemRef(index, el)"
            type="button"
            class="room-menu-action context-menu-item"
            :class="{ 'room-menu-danger': item.tone === 'destructive' }"
            :role="item.checked !== undefined ? 'menuitemradio' : 'menuitem'"
            :aria-checked="
              item.checked !== undefined ? (item.checked ? 'true' : 'false') : undefined
            "
            :aria-disabled="isItemDisabled(item) ? 'true' : undefined"
            :disabled="isItemDisabled(item)"
            :data-highlighted="activeIndex === index ? '' : undefined"
            :data-disabled="isItemDisabled(item) ? '' : undefined"
            :data-menu-item-id="item.id"
            tabindex="-1"
            @pointerenter="handleRootItemPointerEnter(index, item)"
            @mousedown.prevent
            @click="handleActionClick(item)"
          >
            <span v-if="hasRootLeadingSlot" class="context-menu-item-leading" aria-hidden="true">
              <AppIcon v-if="item.loading" name="loader" class="app-spinner" />
              <AppIcon
                v-else-if="item.checked === true"
                name="check"
                class="context-menu-item-check"
              />
              <AppIcon v-else-if="item.icon" :name="item.icon" />
            </span>
            <span class="context-menu-item-label">{{ item.label }}</span>
            <span v-if="item.shortcut" class="context-menu-item-shortcut" aria-hidden="true">
              {{ item.shortcut }}
            </span>
          </button>
        </template>
      </div>

      <div
        v-if="activeSubmenuItem"
        ref="submenuRef"
        data-context-menu-host="true"
        data-context-menu-submenu="true"
        role="menu"
        tabindex="-1"
        class="room-switcher-menu context-menu-surface context-menu-submenu"
        :aria-label="activeSubmenuItem.label || t('contextMenu.submenuAria')"
        :data-side="submenuPosition.side"
        :style="submenuStyle"
        @contextmenu.prevent.stop
        @pointerdown.stop
      >
        <template
          v-for="(child, childIndex) in activeSubmenuItem.items"
          :key="itemKey(child, childIndex)"
        >
          <hr v-if="child.kind === 'separator'" class="context-menu-separator" role="separator" />
          <button
            v-else-if="child.kind !== 'submenu'"
            :ref="(el) => setSubmenuItemRef(childIndex, el)"
            type="button"
            class="room-menu-action context-menu-item"
            :class="{ 'room-menu-danger': child.tone === 'destructive' }"
            :role="child.checked !== undefined ? 'menuitemradio' : 'menuitem'"
            :aria-checked="
              child.checked !== undefined ? (child.checked ? 'true' : 'false') : undefined
            "
            :aria-disabled="isItemDisabled(child) ? 'true' : undefined"
            :disabled="isItemDisabled(child)"
            :data-highlighted="
              focusedLevel === 'submenu' && submenuActiveIndex === childIndex ? '' : undefined
            "
            :data-disabled="isItemDisabled(child) ? '' : undefined"
            :data-menu-item-id="child.id"
            tabindex="-1"
            @pointerenter="handleSubmenuItemPointerEnter(childIndex, child)"
            @mousedown.prevent
            @click="handleActionClick(child)"
          >
            <span v-if="hasSubmenuLeadingSlot" class="context-menu-item-leading" aria-hidden="true">
              <AppIcon v-if="child.loading" name="loader" class="app-spinner" />
              <AppIcon
                v-else-if="child.checked === true"
                name="check"
                class="context-menu-item-check"
              />
              <AppIcon v-else-if="child.icon" :name="child.icon" />
            </span>
            <span class="context-menu-item-label">{{ child.label }}</span>
            <span v-if="child.shortcut" class="context-menu-item-shortcut" aria-hidden="true">
              {{ child.shortcut }}
            </span>
          </button>
        </template>
      </div>
    </template>
  </Teleport>
</template>

<script setup lang="ts">
  import {
    computed,
    nextTick,
    onBeforeUnmount,
    ref,
    watch,
    type ComponentPublicInstance,
  } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute } from "vue-router";

  import AppIcon from "@/components/AppIcon.vue";
  import {
    computeContextMenuPosition,
    computeSubmenuPosition,
    isContextMenuDismissEvent,
    isEventTargetInContextMenuHost,
    markContextMenuDismissEvent,
    useContextMenu,
    type ContextMenuActionItem,
    type ContextMenuItem,
    type ContextMenuPosition,
    type ContextMenuRect,
    type ContextMenuSubmenuItem,
    type ContextMenuSubmenuPosition,
  } from "@/services/contextMenu";

  const ESTIMATED_MENU_WIDTH = 220;
  const ESTIMATED_ITEM_HEIGHT = 36;
  const MENU_VERTICAL_PADDING = 14;

  const { t } = useI18n();
  const route = useRoute();
  const contextMenu = useContextMenu();
  const state = contextMenu.state;

  const menuRef = ref<HTMLElement | null>(null);
  const submenuRef = ref<HTMLElement | null>(null);
  const rootItemRefs = new Map<number, HTMLElement>();
  const submenuItemRefs = new Map<number, HTMLElement>();

  const activeIndex = ref(-1);
  const openSubmenuIndex = ref<number | null>(null);
  const submenuActiveIndex = ref(-1);
  const focusedLevel = ref<"root" | "submenu">("root");

  const menuPosition = ref<ContextMenuPosition>({ x: 0, y: 0 });
  const submenuPosition = ref<ContextMenuSubmenuPosition>({ x: 0, y: 0, side: "right" });

  let listenersAttached = false;

  const resolvedAriaLabel = computed(() => state.ariaLabel || t("contextMenu.menuAria"));

  const activeSubmenuItem = computed<ContextMenuSubmenuItem | null>(() => {
    if (openSubmenuIndex.value === null) {
      return null;
    }
    const candidate = state.items[openSubmenuIndex.value];
    if (!candidate || candidate.kind !== "submenu" || candidate.disabled) {
      return null;
    }
    return candidate;
  });

  const hasRootLeadingSlot = computed(() => hasLeadingSlot(state.items));
  const hasSubmenuLeadingSlot = computed(() =>
    activeSubmenuItem.value ? hasLeadingSlot(activeSubmenuItem.value.items) : false,
  );

  const menuStyle = computed(() => ({
    left: `${menuPosition.value.x}px`,
    top: `${menuPosition.value.y}px`,
  }));

  const submenuStyle = computed(() => ({
    left: `${submenuPosition.value.x}px`,
    top: `${submenuPosition.value.y}px`,
  }));

  function hasLeadingSlot(items: readonly ContextMenuItem[]): boolean {
    return items.some((item) => {
      if (item.kind === "separator") {
        return false;
      }
      if (item.kind === "submenu") {
        return Boolean(item.icon);
      }
      return Boolean(item.icon || item.loading || item.checked !== undefined);
    });
  }

  function itemKey(item: ContextMenuItem, index: number): string {
    if (item.id) {
      return item.id;
    }
    return `${item.kind ?? "action"}-${index}`;
  }

  function isItemDisabled(item: ContextMenuItem): boolean {
    if (item.kind === "separator") {
      return true;
    }
    if (item.kind === "submenu") {
      return Boolean(item.disabled) || !item.items.some((child) => !isItemDisabled(child));
    }
    return Boolean(item.disabled || item.loading);
  }

  function getEnabledIndices(items: readonly ContextMenuItem[]): number[] {
    const indices: number[] = [];
    for (let index = 0; index < items.length; index += 1) {
      const item = items[index];
      if (item && !isItemDisabled(item)) {
        indices.push(index);
      }
    }
    return indices;
  }

  function resolveViewportSize(): { width: number; height: number } {
    if (typeof window === "undefined") {
      return { width: 1280, height: 720 };
    }
    return {
      width: typeof window.innerWidth === "number" ? window.innerWidth : 1280,
      height: typeof window.innerHeight === "number" ? window.innerHeight : 720,
    };
  }

  function estimateMenuHeight(items: readonly ContextMenuItem[]): number {
    let height = MENU_VERTICAL_PADDING;
    for (const item of items) {
      height += item.kind === "separator" ? 9 : ESTIMATED_ITEM_HEIGHT;
    }
    return height;
  }

  function setItemRef(
    bucket: Map<number, HTMLElement>,
    index: number,
    el: Element | ComponentPublicInstance | null,
  ): void {
    if (el && typeof el === "object" && "focus" in el && typeof el.focus === "function") {
      bucket.set(index, el as HTMLElement);
      return;
    }
    bucket.delete(index);
  }

  function setRootItemRef(index: number, el: Element | ComponentPublicInstance | null): void {
    setItemRef(rootItemRefs, index, el);
  }

  function setSubmenuItemRef(index: number, el: Element | ComponentPublicInstance | null): void {
    setItemRef(submenuItemRefs, index, el);
  }

  function focusElement(el: HTMLElement | null | undefined): void {
    if (el && typeof el.focus === "function") {
      el.focus({ preventScroll: true });
    }
  }

  function updateMenuPosition(): void {
    const viewport = resolveViewportSize();
    const rect =
      menuRef.value && typeof menuRef.value.getBoundingClientRect === "function"
        ? menuRef.value.getBoundingClientRect()
        : null;
    const width = rect && rect.width > 0 ? rect.width : ESTIMATED_MENU_WIDTH;
    const height = rect && rect.height > 0 ? rect.height : estimateMenuHeight(state.items);
    menuPosition.value = computeContextMenuPosition({
      x: state.x,
      y: state.y,
      menuWidth: width,
      menuHeight: height,
      viewportWidth: viewport.width,
      viewportHeight: viewport.height,
    });
  }

  function resolveSubmenuAnchorRect(index: number): ContextMenuRect {
    const triggerEl = rootItemRefs.get(index);
    if (triggerEl && typeof triggerEl.getBoundingClientRect === "function") {
      const rect = triggerEl.getBoundingClientRect();
      return {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
        width: rect.width,
        height: rect.height,
      };
    }
    return {
      left: menuPosition.value.x,
      top: menuPosition.value.y + index * ESTIMATED_ITEM_HEIGHT,
      right: menuPosition.value.x + ESTIMATED_MENU_WIDTH,
      bottom: menuPosition.value.y + (index + 1) * ESTIMATED_ITEM_HEIGHT,
      width: ESTIMATED_MENU_WIDTH,
      height: ESTIMATED_ITEM_HEIGHT,
    };
  }

  function updateSubmenuPosition(index: number): void {
    const submenuItem = state.items[index];
    if (!submenuItem || submenuItem.kind !== "submenu") {
      return;
    }
    const viewport = resolveViewportSize();
    const rect =
      submenuRef.value && typeof submenuRef.value.getBoundingClientRect === "function"
        ? submenuRef.value.getBoundingClientRect()
        : null;
    const width = rect && rect.width > 0 ? rect.width : ESTIMATED_MENU_WIDTH;
    const height = rect && rect.height > 0 ? rect.height : estimateMenuHeight(submenuItem.items);
    submenuPosition.value = computeSubmenuPosition({
      parentRect: resolveSubmenuAnchorRect(index),
      submenuWidth: width,
      submenuHeight: height,
      viewportWidth: viewport.width,
      viewportHeight: viewport.height,
    });
  }

  function closeSubmenu(restoreParentFocus: boolean): void {
    const previousIndex = openSubmenuIndex.value;
    openSubmenuIndex.value = null;
    submenuActiveIndex.value = -1;
    submenuItemRefs.clear();
    focusedLevel.value = "root";
    if (restoreParentFocus && previousIndex !== null) {
      activeIndex.value = previousIndex;
      focusElement(rootItemRefs.get(previousIndex) ?? menuRef.value);
    }
  }

  function openSubmenu(index: number, enterSubmenu: boolean): void {
    const item = state.items[index];
    if (!item || item.kind !== "submenu" || isItemDisabled(item)) {
      return;
    }
    openSubmenuIndex.value = index;
    activeIndex.value = index;
    const enabledChildren = getEnabledIndices(item.items);
    if (enterSubmenu) {
      focusedLevel.value = "submenu";
      submenuActiveIndex.value = enabledChildren[0] ?? -1;
    } else {
      focusedLevel.value = "root";
      submenuActiveIndex.value = -1;
    }
    updateSubmenuPosition(index);
    void nextTick(() => {
      if (!state.open || openSubmenuIndex.value !== index) {
        return;
      }
      updateSubmenuPosition(index);
      if (enterSubmenu && submenuActiveIndex.value >= 0) {
        focusElement(submenuItemRefs.get(submenuActiveIndex.value) ?? submenuRef.value);
      }
    });
  }

  function handleActionClick(item: ContextMenuActionItem): void {
    if (isItemDisabled(item)) {
      return;
    }
    contextMenu.close({ reason: "select", restoreFocus: false });
    void item.onSelect();
  }

  function handleSubmenuTriggerClick(index: number, item: ContextMenuSubmenuItem): void {
    if (isItemDisabled(item)) {
      return;
    }
    if (openSubmenuIndex.value === index) {
      closeSubmenu(false);
      return;
    }
    openSubmenu(index, false);
  }

  function handleRootItemPointerEnter(index: number, item: ContextMenuItem): void {
    if (isItemDisabled(item)) {
      return;
    }
    activeIndex.value = index;
    focusedLevel.value = "root";
    if (item.kind === "submenu") {
      if (openSubmenuIndex.value !== index) {
        openSubmenu(index, false);
      }
      return;
    }
    if (openSubmenuIndex.value !== null) {
      closeSubmenu(false);
    }
  }

  function handleSubmenuItemPointerEnter(index: number, item: ContextMenuItem): void {
    if (isItemDisabled(item)) {
      return;
    }
    focusedLevel.value = "submenu";
    submenuActiveIndex.value = index;
  }

  function moveActive(direction: "next" | "prev" | "first" | "last"): void {
    const isSubmenu = focusedLevel.value === "submenu" && activeSubmenuItem.value !== null;
    const items = isSubmenu ? activeSubmenuItem.value!.items : state.items;
    const enabled = getEnabledIndices(items);
    if (enabled.length === 0) {
      return;
    }

    const current = isSubmenu ? submenuActiveIndex.value : activeIndex.value;
    const currentPos = enabled.indexOf(current);
    let nextIndex: number;

    if (direction === "first") {
      nextIndex = enabled[0]!;
    } else if (direction === "last") {
      nextIndex = enabled[enabled.length - 1]!;
    } else if (direction === "next") {
      nextIndex = currentPos < 0 ? enabled[0]! : enabled[(currentPos + 1) % enabled.length]!;
    } else {
      nextIndex =
        currentPos < 0
          ? enabled[enabled.length - 1]!
          : enabled[(currentPos - 1 + enabled.length) % enabled.length]!;
    }

    if (isSubmenu) {
      submenuActiveIndex.value = nextIndex;
      focusElement(submenuItemRefs.get(nextIndex) ?? submenuRef.value);
      return;
    }

    activeIndex.value = nextIndex;
    if (openSubmenuIndex.value !== null && openSubmenuIndex.value !== nextIndex) {
      closeSubmenu(false);
    }
    focusElement(rootItemRefs.get(nextIndex) ?? menuRef.value);
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (!state.open || event.isComposing || event.keyCode === 229) {
      return;
    }

    switch (event.key) {
      case "Escape": {
        event.preventDefault();
        event.stopPropagation();
        markContextMenuDismissEvent(event);
        if (openSubmenuIndex.value !== null) {
          closeSubmenu(true);
          return;
        }
        contextMenu.close({ reason: "escape", restoreFocus: true });
        return;
      }
      case "ArrowDown": {
        event.preventDefault();
        event.stopPropagation();
        moveActive("next");
        return;
      }
      case "ArrowUp": {
        event.preventDefault();
        event.stopPropagation();
        moveActive("prev");
        return;
      }
      case "Home": {
        event.preventDefault();
        event.stopPropagation();
        moveActive("first");
        return;
      }
      case "End": {
        event.preventDefault();
        event.stopPropagation();
        moveActive("last");
        return;
      }
      case "ArrowRight": {
        if (focusedLevel.value !== "root") {
          return;
        }
        const item = state.items[activeIndex.value];
        if (item?.kind === "submenu" && !isItemDisabled(item)) {
          event.preventDefault();
          event.stopPropagation();
          openSubmenu(activeIndex.value, true);
        }
        return;
      }
      case "ArrowLeft": {
        if (openSubmenuIndex.value !== null) {
          event.preventDefault();
          event.stopPropagation();
          closeSubmenu(true);
        }
        return;
      }
      case "Enter":
      case " ": {
        event.preventDefault();
        event.stopPropagation();
        if (focusedLevel.value === "submenu" && activeSubmenuItem.value) {
          const child = activeSubmenuItem.value.items[submenuActiveIndex.value];
          if (child && child.kind !== "separator" && child.kind !== "submenu") {
            handleActionClick(child);
          }
          return;
        }
        const item = state.items[activeIndex.value];
        if (!item || item.kind === "separator" || isItemDisabled(item)) {
          return;
        }
        if (item.kind === "submenu") {
          openSubmenu(activeIndex.value, true);
          return;
        }
        handleActionClick(item);
        return;
      }
      case "Tab": {
        contextMenu.close({ reason: "tab", restoreFocus: false });
        return;
      }
      default:
        return;
    }
  }

  function handleOutsidePointerDown(event: Event): void {
    if (
      !state.open ||
      isContextMenuDismissEvent(event) ||
      isEventTargetInContextMenuHost(event.target)
    ) {
      return;
    }
    markContextMenuDismissEvent(event);
    contextMenu.close({ reason: "outside", restoreFocus: false });
  }

  function handleWindowScroll(event: Event): void {
    if (!state.open || isEventTargetInContextMenuHost(event.target)) {
      return;
    }
    contextMenu.close({ reason: "scroll", restoreFocus: false });
  }

  function handleWindowResize(): void {
    if (!state.open) {
      return;
    }
    contextMenu.close({ reason: "resize", restoreFocus: false });
  }

  function handleWindowBlur(): void {
    if (!state.open) {
      return;
    }
    contextMenu.close({ reason: "blur", restoreFocus: false });
  }

  function attachOpenListeners(): void {
    if (
      listenersAttached ||
      typeof window === "undefined" ||
      typeof window.addEventListener !== "function"
    ) {
      return;
    }
    window.addEventListener("pointerdown", handleOutsidePointerDown, true);
    window.addEventListener("scroll", handleWindowScroll, true);
    window.addEventListener("keydown", handleKeydown, true);
    window.addEventListener("resize", handleWindowResize);
    window.addEventListener("blur", handleWindowBlur);
    listenersAttached = true;
  }

  function detachOpenListeners(): void {
    if (
      !listenersAttached ||
      typeof window === "undefined" ||
      typeof window.removeEventListener !== "function"
    ) {
      return;
    }
    window.removeEventListener("pointerdown", handleOutsidePointerDown, true);
    window.removeEventListener("scroll", handleWindowScroll, true);
    window.removeEventListener("keydown", handleKeydown, true);
    window.removeEventListener("resize", handleWindowResize);
    window.removeEventListener("blur", handleWindowBlur);
    listenersAttached = false;
  }

  watch(
    () => [state.open, state.openSeq] as const,
    ([open]) => {
      if (!open) {
        detachOpenListeners();
        rootItemRefs.clear();
        submenuItemRefs.clear();
        activeIndex.value = -1;
        openSubmenuIndex.value = null;
        submenuActiveIndex.value = -1;
        focusedLevel.value = "root";
        return;
      }

      rootItemRefs.clear();
      submenuItemRefs.clear();
      openSubmenuIndex.value = null;
      submenuActiveIndex.value = -1;
      focusedLevel.value = "root";

      const enabled = getEnabledIndices(state.items);
      activeIndex.value = state.source === "keyboard" ? (enabled[0] ?? -1) : -1;

      updateMenuPosition();
      attachOpenListeners();

      void nextTick(() => {
        if (!state.open) {
          return;
        }
        updateMenuPosition();
        if (state.source === "keyboard" && activeIndex.value >= 0) {
          focusElement(rootItemRefs.get(activeIndex.value) ?? menuRef.value);
          return;
        }
        focusElement(menuRef.value);
      });
    },
    { immediate: true },
  );

  watch(
    () => route.fullPath,
    () => {
      if (state.open) {
        contextMenu.close({ reason: "route", restoreFocus: false });
      }
    },
  );

  onBeforeUnmount(() => {
    detachOpenListeners();
    rootItemRefs.clear();
    submenuItemRefs.clear();
    if (state.open) {
      contextMenu.close({ reason: "programmatic", restoreFocus: false });
    }
  });

  defineExpose({
    activeIndex,
    openSubmenuIndex,
    submenuActiveIndex,
    focusedLevel,
    menuPosition,
    submenuPosition,
    handleKeydown,
    handleOutsidePointerDown,
    handleWindowScroll,
    handleWindowResize,
    handleWindowBlur,
    handleActionClick,
    handleRootItemPointerEnter,
    handleSubmenuItemPointerEnter,
    handleSubmenuTriggerClick,
  });
</script>
