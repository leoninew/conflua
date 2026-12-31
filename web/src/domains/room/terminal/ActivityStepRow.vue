<template>
  <div
    class="activity-step-row"
    :class="{
      'is-running': item.status === 'running',
      'is-failed': item.status === 'failed',
      'is-conflua-mcp': Boolean(item.confluaSummary),
    }"
  >
    <button
      type="button"
      class="activity-row-trigger activity-step-trigger"
      :class="{ 'is-static': !hasDetails }"
      :aria-expanded="hasDetails ? expanded : undefined"
      :disabled="!hasDetails"
      @click="$emit('toggle')"
    >
      <span class="activity-row-icon activity-step-kind-icon">
        <AppIcon :name="kindIcon" />
      </span>

      <span class="activity-step-main">
        <span
          class="activity-step-title"
          :class="{ 'is-mono': item.stepKind === 'command' && !confluaDisplay }"
          :title="displayTitle"
        >
          {{ displayTitle }}
        </span>
        <span v-if="confluaDisplay?.badgeText" class="status-badge activity-chip">
          {{ confluaDisplay.badgeText }}
        </span>
        <span
          v-if="confluaDisplay?.previewText"
          class="activity-step-preview"
          :title="confluaDisplay.previewText"
        >
          {{ confluaDisplay.previewText }}
        </span>
        <span v-else-if="fileCountChip" class="status-badge activity-chip">
          {{ fileCountChip }}
        </span>
      </span>

      <span class="activity-step-meta">
        <span
          v-if="item.exitCode !== undefined"
          class="status-badge activity-chip"
          :data-tone="item.exitCode !== 0 ? 'danger' : undefined"
        >
          {{ t("terminal.activity.stepExitCode", { code: item.exitCode }) }}
        </span>
        <span v-if="durationLabel" class="activity-step-duration">
          {{ durationLabel }}
        </span>
        <span
          class="activity-step-status-icon"
          :data-status="item.status"
          :title="t(`terminal.activity.stepStatus.${item.status}`)"
        >
          <AppIcon :name="statusIcon" />
        </span>
        <span v-if="hasDetails" class="activity-row-chevron" :class="{ 'is-expanded': expanded }">
          <AppIcon name="chevron" />
        </span>
      </span>
    </button>

    <div v-if="expanded && hasDetails" class="activity-step-detail">
      <div v-if="item.error" class="activity-step-section is-error">
        <div class="activity-step-section-header">
          <span class="activity-step-section-label">{{ t("terminal.activity.stepError") }}</span>
        </div>
        <pre class="activity-code-block is-error">{{ item.error }}</pre>
      </div>

      <div v-if="item.files.length > 0" class="activity-step-section">
        <div class="activity-step-section-header">
          <span class="activity-step-section-label">
            {{ t("terminal.activity.stepFiles", { count: item.files.length }) }}
          </span>
        </div>
        <ActivityDiffPreview :files="item.files" />
      </div>

      <div v-if="formattedInput" class="activity-step-section">
        <div class="activity-step-section-header">
          <span class="activity-step-section-label">{{ t("terminal.activity.stepInput") }}</span>
          <button
            type="button"
            class="activity-inline-copy"
            @click="copySection('input', formattedInput)"
          >
            <AppIcon :name="copiedValue === 'input' ? 'check' : 'copy'" />
            <span>{{
              copiedValue === "input" ? t("terminal.activity.copied") : t("terminal.activity.copy")
            }}</span>
          </button>
        </div>
        <pre class="activity-code-block">{{ formattedInput }}</pre>
      </div>

      <div v-if="item.progressLines.length > 0" class="activity-step-section">
        <div class="activity-step-section-header">
          <span class="activity-step-section-label">{{ t("terminal.activity.stepProgress") }}</span>
        </div>
        <pre class="activity-code-block">{{ item.progressLines.join("\n") }}</pre>
      </div>

      <div v-if="formattedOutput" class="activity-step-section">
        <div class="activity-step-section-header">
          <span class="activity-step-section-label">{{ t("terminal.activity.stepOutput") }}</span>
          <button
            type="button"
            class="activity-inline-copy"
            @click="copySection('output', formattedOutput)"
          >
            <AppIcon :name="copiedValue === 'output' ? 'check' : 'copy'" />
            <span>{{
              copiedValue === "output" ? t("terminal.activity.copied") : t("terminal.activity.copy")
            }}</span>
          </button>
        </div>
        <pre class="activity-code-block">{{ formattedOutput }}</pre>
        <p v-if="item.truncated" class="activity-truncated-note">
          {{ t("terminal.activity.stepTruncated") }}
        </p>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import ActivityDiffPreview from "@/domains/room/terminal/ActivityDiffPreview.vue";
  import { useTimedCopy } from "@/domains/settings/useSettingsCardHelpers";
  import {
    formatJsonDetail,
    renderConfluaMcpSummary,
    type ActivityStepItem,
  } from "@/services/memberTerminal";

  const props = defineProps<{
    item: ActivityStepItem;
    expanded: boolean;
  }>();

  defineEmits<{
    toggle: [];
  }>();

  const { t } = useI18n();
  const { copiedValue, copy } = useTimedCopy();

  const confluaDisplay = computed(() => {
    if (!props.item.confluaSummary) {
      return null;
    }
    return renderConfluaMcpSummary(props.item.confluaSummary, (key, params) =>
      params ? t(key, params) : t(key),
    );
  });

  const displayTitle = computed(() => {
    if (confluaDisplay.value) {
      return confluaDisplay.value.summaryText;
    }
    if (props.item.stepKind === "command") {
      const trimmed = props.item.title.trim();
      return trimmed.startsWith("$ ") ? trimmed : `$ ${trimmed}`;
    }
    return props.item.title;
  });

  const fileCountChip = computed(() => {
    if (props.item.stepKind !== "file_change" || props.item.files.length <= 1) {
      return "";
    }
    return t("terminal.activity.stepFilesCount", { count: props.item.files.length });
  });

  const kindIcon = computed(() => {
    switch (props.item.stepKind) {
      case "command":
        return "terminal" as const;
      case "file_change":
        return "file-diff" as const;
      case "mcp":
        return "plug" as const;
      case "web_search":
        return "globe" as const;
      default:
        return "wrench" as const;
    }
  });

  const statusIcon = computed(() => {
    switch (props.item.status) {
      case "running":
        return "loader" as const;
      case "failed":
        return "x-circle" as const;
      default:
        return "check-circle" as const;
    }
  });

  const durationLabel = computed(() => {
    const ms = props.item.durationMs;
    if (ms === undefined || !Number.isFinite(ms)) {
      return "";
    }
    if (ms < 1000) {
      return `${Math.round(ms)}ms`;
    }
    return `${(ms / 1000).toFixed(1)}s`;
  });

  const hasDetails = computed(
    () =>
      Boolean(props.item.error) ||
      props.item.files.length > 0 ||
      props.item.input !== undefined ||
      props.item.progressLines.length > 0 ||
      props.item.output.length > 0,
  );

  const formattedInput = computed(() =>
    props.expanded && props.item.input !== undefined ? formatJsonDetail(props.item.input) : "",
  );

  const formattedOutput = computed(() => {
    if (!props.expanded || !props.item.output) {
      return "";
    }
    if (props.item.error && props.item.output.trim() === props.item.error.trim()) {
      return "";
    }
    return props.item.confluaSummary ? formatJsonDetail(props.item.output) : props.item.output;
  });

  async function copySection(sectionKey: string, text: string): Promise<void> {
    if (!text) {
      return;
    }
    try {
      await copy(text);
      copiedValue.value = sectionKey;
    } catch {
      // Ignore clipboard write errors in restricted contexts.
    }
  }
</script>
