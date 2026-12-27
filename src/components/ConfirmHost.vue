<script setup lang="ts">
import { AlertTriangle } from "lucide-vue-next";
import { confirmState, settleConfirm } from "@/composables/confirm";
</script>

<template>
  <Transition name="fade">
    <div v-if="confirmState.open" class="mask" @click.self="settleConfirm(false)">
      <div class="modal">
        <div class="modal-head">
          <AlertTriangle :size="18" :color="confirmState.opts.danger ? 'var(--err)' : 'var(--warn)'" />
          {{ confirmState.opts.title || "请确认操作" }}
        </div>
        <div class="modal-body">
          <div>{{ confirmState.opts.message }}</div>
          <div v-if="confirmState.opts.detail" class="small mute" style="margin-top: 8px">
            {{ confirmState.opts.detail }}
          </div>
        </div>
        <div class="modal-foot">
          <button class="btn btn-ghost" @click="settleConfirm(false)">
            {{ confirmState.opts.cancelText || "取消" }}
          </button>
          <button
            class="btn"
            :class="confirmState.opts.danger ? 'btn-danger' : 'btn-primary'"
            @click="settleConfirm(true)"
          >
            {{ confirmState.opts.confirmText || "确认执行" }}
          </button>
        </div>
      </div>
    </div>
  </Transition>
</template>
