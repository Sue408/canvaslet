<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import type { Unlisten } from "../api/contract";
import { t } from "../i18n";
import {
  subscribeWindowResized,
  windowClose,
  windowIsMaximized,
  windowMinimize,
  windowToggleMaximize,
} from "../store/engine";
import { toastError } from "../store/ui";

const maximized = ref(false);
let unlisten: Unlisten | null = null;

async function refreshMaximized(): Promise<void> {
  try {
    maximized.value = await windowIsMaximized();
  } catch (error) {
    toastError(error);
  }
}

onMounted(async () => {
  await refreshMaximized();
  try {
    unlisten = await subscribeWindowResized(() => {
      void refreshMaximized();
    });
  } catch (error) {
    toastError(error);
  }
});

onBeforeUnmount(() => {
  unlisten?.();
});

async function run(action: () => Promise<void>): Promise<void> {
  try {
    await action();
  } catch (error) {
    toastError(error);
  }
}
</script>

<template>
  <header class="titlebar" data-tauri-drag-region>
    <div class="window-controls">
      <button
        class="win-ctl"
        type="button"
        :aria-label="t('aria.minimize')"
        :title="t('aria.minimize')"
        @click="run(windowMinimize)"
      >
        <svg class="icon" viewBox="0 0 12 12" aria-hidden="true"><path d="M1 6h10" /></svg>
      </button>
      <button
        class="win-ctl"
        type="button"
        :aria-label="t(maximized ? 'aria.restore' : 'aria.maximize')"
        :title="t(maximized ? 'aria.restore' : 'aria.maximize')"
        @click="run(windowToggleMaximize)"
      >
        <svg v-if="maximized" class="icon" viewBox="0 0 12 12" aria-hidden="true">
          <rect x="1.5" y="3.5" width="7" height="7" />
          <path d="M3.5 3.5V1.5h7v7h-2" />
        </svg>
        <svg v-else class="icon" viewBox="0 0 12 12" aria-hidden="true">
          <rect x="1.5" y="1.5" width="9" height="9" />
        </svg>
      </button>
      <button
        class="win-ctl win-ctl--close"
        type="button"
        :aria-label="t('aria.close')"
        :title="t('aria.close')"
        @click="run(windowClose)"
      >
        <svg class="icon" viewBox="0 0 12 12" aria-hidden="true">
          <path d="m1.5 1.5 9 9M10.5 1.5l-9 9" />
        </svg>
      </button>
    </div>
  </header>
</template>
