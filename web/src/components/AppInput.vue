<template>
  <div
    ref="root"
    class="app-input"
    :class="{
      'is-multiline': multiline,
      'is-invalid': invalid,
      'is-disabled': disabled,
      'is-readonly': readonly,
    }"
  >
    <Primitive
      v-bind="$attrs"
      :as="multiline ? 'textarea' : 'input'"
      class="app-input-control"
      :value="model"
      :disabled="disabled"
      :readonly="readonly"
      :aria-invalid="invalid"
      @input="updateValue"
      @compositionstart="composing = true"
      @compositionend="finishComposition"
    />
    <AppClearButton
      v-if="clearable && model && !readonly"
      :label="clearLabel"
      :disabled="disabled"
      @clear="clear"
    />
  </div>
</template>

<script setup lang="ts">
  import { Primitive } from "reka-ui";
  import { nextTick, ref, watch } from "vue";

  import AppClearButton from "@/components/AppClearButton.vue";

  defineOptions({ inheritAttrs: false });
  const props = withDefaults(
    defineProps<{
      clearLabel?: string;
      clearable?: boolean;
      multiline?: boolean;
      autoresize?: boolean;
      disabled?: boolean;
      readonly?: boolean;
      invalid?: boolean;
    }>(),
    {
      clearLabel: "",
      clearable: true,
    },
  );
  const model = defineModel<string>({ required: true });
  const emit = defineEmits<{ clear: [] }>();
  const root = ref<HTMLElement>();
  const composing = ref(false);

  function resize(): void {
    const control = root.value?.querySelector("textarea");
    if (!props.autoresize || !control) {
      return;
    }
    const scrollTop = control.scrollTop;
    control.style.height = "auto";
    control.style.height = `${control.scrollHeight}px`;
    control.scrollTop = scrollTop;
  }

  watch(model, resize, { flush: "post" });
  watch(
    [root, () => props.multiline, () => props.autoresize],
    ([element, multiline, autoresize], _, onCleanup) => {
      if (!element || !multiline || !autoresize) {
        return;
      }
      resize();
      let observer: ResizeObserver | undefined;
      if (typeof ResizeObserver !== "undefined") {
        let width = element.getBoundingClientRect().width;
        observer = new ResizeObserver(([entry]) => {
          if (!entry || entry.contentRect.width === width) {
            return;
          }
          width = entry.contentRect.width;
          resize();
        });
        observer.observe(element);
      }
      onCleanup(() => {
        observer?.disconnect();
        element.querySelector("textarea")?.style.removeProperty("height");
      });
    },
    { flush: "post" },
  );

  function updateValue(event: Event): void {
    if (!composing.value && !props.readonly) {
      model.value = (event.target as HTMLInputElement | HTMLTextAreaElement).value;
    }
  }

  function finishComposition(event: CompositionEvent): void {
    composing.value = false;
    updateValue(event);
  }

  function focus(): void {
    root.value?.querySelector<HTMLInputElement | HTMLTextAreaElement>("input, textarea")?.focus();
  }

  function selection(): { start: number; end: number } | undefined {
    const control = root.value?.querySelector<HTMLInputElement | HTMLTextAreaElement>(
      "input, textarea",
    );
    if (control?.selectionStart == null || control.selectionEnd == null) {
      return;
    }
    return { start: control.selectionStart, end: control.selectionEnd };
  }

  async function setSelection(start: number, end = start): Promise<void> {
    await nextTick();
    if (props.disabled || props.readonly || composing.value) {
      return;
    }
    const control = root.value?.querySelector<HTMLInputElement | HTMLTextAreaElement>(
      "input, textarea",
    );
    control?.focus();
    control?.setSelectionRange(start, end);
  }

  async function clear(): Promise<void> {
    if (props.disabled || props.readonly) {
      return;
    }
    model.value = "";
    emit("clear");
    await nextTick();
    focus();
  }

  defineExpose({ focus, selection, setSelection });
</script>

<style>
  .app-input.is-readonly {
    background: hsl(var(--muted) / 0.5);
  }

  .app-input.is-readonly .app-input-control {
    padding-right: 10px;
    color: hsl(var(--muted-foreground));
    cursor: default;
  }
</style>
