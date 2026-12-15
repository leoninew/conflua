<template>
  <div class="activity-diff-list">
    <div v-for="(file, index) in files" :key="`${file.path}-${index}`" class="activity-diff-file">
      <div class="activity-diff-file-header">
        <span class="activity-diff-action" :data-action="file.action">
          {{ t(`terminal.activity.fileAction.${file.action}`) }}
        </span>
        <span class="activity-diff-path" :title="file.path">{{ file.path }}</span>
      </div>
      <div v-if="file.diff" class="activity-diff-code" role="region" :aria-label="file.path">
        <div
          v-for="(line, lineIndex) in parseDiffLines(file.diff)"
          :key="lineIndex"
          class="activity-diff-line"
          :class="line.kindClass"
        >
          {{ line.text || " " }}
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
  import { useI18n } from "vue-i18n";

  import type { ActivityFileChange } from "@/services/memberTerminal";

  defineProps<{
    files: ActivityFileChange[];
  }>();

  const { t } = useI18n();

  type DiffLine = {
    text: string;
    kindClass: string;
  };

  function parseDiffLines(diff: string): DiffLine[] {
    return diff.split("\n").map((line) => {
      if (line.startsWith("@@")) {
        return { text: line, kindClass: "is-hunk" };
      }
      if (
        line.startsWith("diff ") ||
        line.startsWith("index ") ||
        line.startsWith("--- ") ||
        line.startsWith("+++ ")
      ) {
        return { text: line, kindClass: "is-meta" };
      }
      if (line.startsWith("+")) {
        return { text: line, kindClass: "is-add" };
      }
      if (line.startsWith("-")) {
        return { text: line, kindClass: "is-del" };
      }
      return { text: line, kindClass: "is-context" };
    });
  }
</script>
