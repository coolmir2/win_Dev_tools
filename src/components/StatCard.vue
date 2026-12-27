<script setup lang="ts">
defineProps<{
  label: string;
  value: string | number;
  unit?: string;
  meta?: string;
  tone?: "default" | "ok" | "warn" | "err";
}>();
</script>

<template>
  <div class="stat">
    <div class="stat-label">{{ label }}</div>
    <div class="stat-value" :style="tone && tone !== 'default' ? { color: `var(--${tone})` } : undefined">
      {{ value }}<small v-if="unit">{{ unit }}</small>
    </div>
    <div v-if="meta" class="stat-meta">{{ meta }}</div>
    <div v-if="$slots.default" style="margin-top: 2px">
      <slot />
    </div>
  </div>
</template>
