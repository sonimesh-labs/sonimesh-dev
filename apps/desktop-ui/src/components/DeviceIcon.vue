<script setup lang="ts">
withDefaults(defineProps<{ name: 'phone' | 'computer' | 'headphones' | 'volume' | 'muted' | 'bluetooth' | 'back' | 'minimize' | 'close' | 'settings'; size?: number }>(), { size: 24 })
</script>
<template>
  <!-- Feather: smartphone, monitor, headphones, volume-2, volume-x, bluetooth, arrow-left, minus, x, settings (MIT). -->
  <svg :width="size" :height="size" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <template v-if="name === 'bluetooth'"><path d="M6.5 6.5 17.5 17.5 12 23V1l5.5 5.5L6.5 17.5" /></template>
    <template v-else-if="name === 'back'"><path d="M19 12H5M12 19l-7-7 7-7" /></template>
    <template v-else-if="name === 'minimize'"><path d="M5 12h14" /></template>
    <template v-else-if="name === 'close'"><path d="M18 6 6 18M6 6l12 12" /></template>
    <template v-else-if="name === 'settings'"><circle cx="12" cy="12" r="3" /><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z" /></template>
    <template v-else-if="name === 'phone'"><rect x="5" y="2" width="14" height="20" rx="2" /><path d="M12 18h.01" /></template>
    <template v-else-if="name === 'computer'"><rect x="2" y="3" width="20" height="14" rx="2" /><path d="M8 21h8M12 17v4" /></template>
    <template v-else-if="name === 'headphones'"><path d="M3 18v-6a9 9 0 0 1 18 0v6M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3zM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3z" /></template>
    <template v-else><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" /><path v-if="name === 'volume'" d="M19.07 4.93a10 10 0 0 1 0 14.14M15.54 8.46a5 5 0 0 1 0 7.07" /><path v-else d="m23 9-6 6m0-6 6 6" /></template>
  </svg>
</template>
