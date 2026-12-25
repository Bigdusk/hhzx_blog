<script setup lang="ts">
import { computed } from 'vue'
import { CheckmarkOutline } from '@vicons/ionicons5'
import { DEFAULT_THEME_COLOR, THEME_COLOR_PRESETS, normalizeHex } from '@/utils/themeColor'

const props = withDefaults(
  defineProps<{
    modelValue: string
    showLabels?: boolean
  }>(),
  { showLabels: false },
)

const emit = defineEmits<{ 'update:modelValue': [value: string] }>()

const selectedColor = computed(() => normalizeHex(props.modelValue) || DEFAULT_THEME_COLOR)
const presetValues = new Set(THEME_COLOR_PRESETS.map((preset) => preset.value))
const isCustomSelected = computed(() => !presetValues.has(selectedColor.value))

function pick(value: string) {
  emit('update:modelValue', value)
}

function onCustomInput(event: Event) {
  const normalized = normalizeHex((event.target as HTMLInputElement).value)
  if (normalized) pick(normalized)
}
</script>

<template>
  <div class="theme-swatches" :class="{ 'with-labels': showLabels }" role="group" aria-label="选择主题颜色">
    <button
      v-for="preset in THEME_COLOR_PRESETS"
      :key="preset.value"
      type="button"
      class="swatch-item"
      :class="{ active: selectedColor === preset.value }"
      :aria-label="`${preset.name} ${preset.value}`"
      :aria-pressed="selectedColor === preset.value"
      :title="preset.value === DEFAULT_THEME_COLOR ? `${preset.name}（默认） ${preset.value}` : `${preset.name} ${preset.value}`"
      @click="pick(preset.value)"
    >
      <span class="swatch" :style="{ '--swatch': preset.value }">
        <n-icon v-if="selectedColor === preset.value" :component="CheckmarkOutline" />
      </span>
      <small v-if="showLabels" :class="{ 'default-label': preset.value === DEFAULT_THEME_COLOR }">{{ preset.name }}</small>
    </button>

    <label
      class="swatch-item custom-item"
      :class="{ active: isCustomSelected }"
      :title="`自定义颜色 ${selectedColor}`"
    >
      <input
        type="color"
        class="custom-color-input"
        :value="selectedColor"
        aria-label="自定义主题颜色"
        @input="onCustomInput"
      />
      <span class="swatch custom" :style="{ '--swatch': selectedColor }">
        <n-icon v-if="isCustomSelected" :component="CheckmarkOutline" />
        <span v-else class="plus">+</span>
      </span>
      <small v-if="showLabels">自定义</small>
    </label>
  </div>
</template>

<style scoped>
.theme-swatches {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  flex-wrap: wrap;
}

.swatch-item {
  display: inline-flex;
  flex-direction: column;
  align-items: center;
  gap: 5px;
  padding: 0;
  border: 0;
  color: var(--muted);
  background: transparent;
  cursor: pointer;
}

.swatch {
  position: relative;
  display: inline-grid;
  place-items: center;
  width: 26px;
  height: 26px;
  border: 2px solid color-mix(in srgb, var(--surface) 82%, white);
  border-radius: 50%;
  color: #fffdf8;
  background: var(--swatch);
  box-shadow: 0 0 0 1px color-mix(in srgb, var(--text) 14%, transparent), 0 3px 8px color-mix(in srgb, var(--swatch) 32%, transparent);
  transition: transform 0.18s ease, box-shadow 0.18s ease;
}

.swatch-item:hover .swatch {
  transform: translateY(-2px) scale(1.06);
}

.swatch-item.active .swatch {
  box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--swatch), 0 4px 10px color-mix(in srgb, var(--swatch) 35%, transparent);
}

.swatch :deep(svg) {
  width: 15px;
  height: 15px;
  stroke-width: 3.4;
  filter: drop-shadow(0 1px 1px rgba(0, 0, 0, 0.3));
}

.swatch-item small {
  max-width: 48px;
  overflow: hidden;
  color: var(--muted);
  font-size: 11px;
  line-height: 1.3;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.swatch-item.active small {
  color: var(--text);
  font-weight: 700;
}

.swatch-item .default-label::after {
  content: '默认';
  display: block;
  margin-top: 1px;
  color: var(--accent-strong);
  font-size: 9px;
  font-weight: 700;
  letter-spacing: 0.08em;
  line-height: 1.1;
}

.with-labels {
  gap: 14px;
}

.with-labels .swatch {
  width: 34px;
  height: 34px;
}

.custom-item {
  position: relative;
}

.custom .plus {
  color: #fff;
  font-size: 17px;
  font-weight: 500;
  line-height: 1;
  text-shadow: 0 1px 2px rgba(0, 0, 0, 0.35);
}

.custom-color-input {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 26px;
  padding: 0;
  border: 0;
  opacity: 0;
  cursor: pointer;
}

.with-labels .custom-color-input {
  height: 34px;
}
</style>
