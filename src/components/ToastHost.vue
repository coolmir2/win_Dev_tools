<script setup lang="ts">
import { toasts } from "@/composables/toast";
</script>

<template>
  <div class="toasts">
    <TransitionGroup name="toast">
      <div v-for="t in toasts" :key="t.id" class="toast" :class="t.type">
        <span class="dot" :class="t.type === 'ok' ? 'dot-ok' : t.type === 'err' ? 'dot-err' : 'dot-warn'" />
        <span class="grow">{{ t.message }}</span>
      </div>
    </TransitionGroup>
  </div>
</template>
