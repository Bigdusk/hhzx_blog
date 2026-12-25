<script setup lang="ts">
import { nextTick, onMounted, ref, watch } from 'vue'

const props = defineProps<{ html: string }>()
const container = ref<HTMLDivElement | null>(null)

/**
 * Render trusted footer HTML configured by an administrator.
 * Browsers do not execute <script> elements created through innerHTML, so script nodes
 * are replaced with fresh executable elements after mounting. Only settings:manage
 * administrators can edit this value.
 */
function renderFooterHtml() {
  const root = container.value
  if (!root) return
  root.replaceChildren()
  if (!props.html) return

  const template = document.createElement('template')
  template.innerHTML = props.html
  root.appendChild(template.content.cloneNode(true))

  root.querySelectorAll('script').forEach((inertScript) => {
    const executable = document.createElement('script')
    Array.from(inertScript.attributes).forEach((attribute) => {
      executable.setAttribute(attribute.name, attribute.value)
    })
    executable.text = inertScript.textContent || ''
    inertScript.replaceWith(executable)
  })
}

onMounted(renderFooterHtml)
watch(
  () => props.html,
  () => {
    nextTick(renderFooterHtml)
  },
)
</script>

<template>
  <div ref="container" class="footer-custom-html"></div>
</template>
