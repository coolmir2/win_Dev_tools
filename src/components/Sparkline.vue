<script setup lang="ts">
import { computed } from "vue";

const props = withDefaults(
  defineProps<{
    data: number[];
    max?: number;
    height?: number;
    color?: string;
    fill?: boolean;
  }>(),
  { max: 100, height: 56, color: "#4c8dff", fill: true }
);

const w = 300;

const points = computed(() => {
  const d = props.data.length ? props.data : [0];
  const max = props.max || 1;
  const step = w / Math.max(1, d.length - 1);
  return d
    .map((v, i) => {
      const x = i * step;
      const y = props.height - Math.min(1, Math.max(0, v / max)) * (props.height - 4) - 2;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
});

const area = computed(() => `0,${props.height} ${points.value} ${w},${props.height}`);
</script>

<template>
  <svg :viewBox="`0 0 ${w} ${height}`" :height="height" width="100%" preserveAspectRatio="none">
    <defs>
      <linearGradient :id="`g-${color.replace('#', '')}`" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" :stop-color="color" stop-opacity="0.28" />
        <stop offset="100%" :stop-color="color" stop-opacity="0" />
      </linearGradient>
    </defs>
    <polygon v-if="fill" :points="area" :fill="`url(#g-${color.replace('#', '')})`" />
    <polyline
      :points="points"
      fill="none"
      :stroke="color"
      stroke-width="1.6"
      stroke-linejoin="round"
      stroke-linecap="round"
      vector-effect="non-scaling-stroke"
    />
  </svg>
</template>
