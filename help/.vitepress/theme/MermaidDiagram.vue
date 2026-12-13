<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { useData } from 'vitepress'

const props = defineProps<{ code: string }>()
const { isDark } = useData()
const svg = ref('')
const error = ref('')
const renderId = `mmd-${Math.random().toString(36).slice(2, 10)}`
let seq = 0

async function renderDiagram() {
  try {
    const { default: mermaid } = await import('mermaid')
    mermaid.initialize({
      startOnLoad: false,
      securityLevel: 'loose',
      theme: isDark.value ? 'dark' : 'neutral',
    })
    const { svg: output } = await mermaid.render(`${renderId}-${++seq}`, decodeURIComponent(props.code))
    svg.value = output
    error.value = ''
  } catch (err) {
    error.value = err instanceof Error ? err.message : String(err)
  }
}

onMounted(renderDiagram)
watch(isDark, renderDiagram)
</script>

<template>
  <div class="conflua-mermaid">
    <div v-if="svg" class="conflua-mermaid-svg" v-html="svg" />
    <pre v-else-if="error" class="conflua-mermaid-error">{{ error }}</pre>
  </div>
</template>

<style scoped>
.conflua-mermaid {
  margin: 16px 0;
  padding: 16px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  background: var(--vp-c-bg-soft);
  overflow-x: auto;
}

.conflua-mermaid-svg :deep(svg) {
  display: block;
  margin: 0 auto;
  max-width: 100%;
  height: auto;
}

.conflua-mermaid-error {
  margin: 0;
  color: var(--vp-c-danger-1);
  font-size: 13px;
  white-space: pre-wrap;
}
</style>
