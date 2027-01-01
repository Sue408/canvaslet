<script setup lang="ts">
import { t } from "../i18n";
import { dismissToast, ui } from "../store/ui";
import AppIcon from "./AppIcon.vue";
</script>

<template>
  <div class="toast-host" aria-live="polite">
    <div
      v-for="item in ui.toasts"
      :key="item.id"
      class="toast"
      :class="`toast-${item.kind}`"
      :role="item.kind === 'error' ? 'alert' : 'status'"
    >
      <span class="toast-text">{{ item.text }}</span>
      <button
        class="toast-close"
        type="button"
        :aria-label="t('aria.dismiss')"
        @click="dismissToast(item.id)"
      >
        <AppIcon name="close" />
      </button>
    </div>
  </div>
</template>
