<script setup lang="ts">
import { languages, languagePreference, setLanguage, t } from '../i18n'

withDefaults(defineProps<{ hideLabel?: boolean }>(), { hideLabel: false })
</script>

<template>
  <label class="language-picker" :class="{ 'language-picker-compact': hideLabel }">
    <span v-if="!hideLabel">{{ t('Language') }}</span>
    <select :aria-label="t('Language')" :value="languagePreference" @change="setLanguage(($event.target as HTMLSelectElement).value)">
      <option value="system">{{ t('Follow system language') }}</option>
      <option v-for="(name, code) in languages" :key="code" :value="code" :lang="code">{{ name }}</option>
    </select>
  </label>
</template>

<style scoped>
.language-picker { display: flex; align-items: center; flex-wrap: wrap; gap: 8px 16px; margin: 16px 0; font-size: 13px; }
.language-picker select { flex: 1 1 180px; min-width: 0; max-width: 100%; font: inherit; padding: 10px; border: 1px solid var(--line, #60706b); border-radius: 10px; background: var(--surface, Canvas); color: inherit; }
.language-picker-compact { margin: 0; }
.language-picker-compact select { flex-basis: 100%; }
</style>
