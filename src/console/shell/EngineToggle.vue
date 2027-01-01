<script setup lang="ts">
import { computed, ref } from "vue";
import { t } from "../i18n";
import { setPaused, snapshot } from "../store/engine";
import { toastError } from "../store/ui";

const busy = ref(false);
const paused = computed(() => snapshot.value?.paused ?? false);
const disabled = computed(() => busy.value || snapshot.value === null);

async function toggle(): Promise<void> {
  if (busy.value || !snapshot.value) return;
  busy.value = true;
  try {
    await setPaused(!snapshot.value.paused);
  } catch (error) {
    toastError(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <button
    class="engine-toggle"
    :class="{ 'is-paused': paused }"
    type="button"
    :aria-pressed="!paused"
    :aria-label="t('engine.state')"
    :disabled="disabled"
    @click="toggle"
  >
    <span class="engine-lamp" aria-hidden="true"></span>
    <svg class="pulse-icon" viewBox="0 0 140 24" preserveAspectRatio="none" aria-hidden="true">
      <path class="pulse-flat" d="M2 12H138" />
      <path
        class="pulse-base"
        pathLength="100"
        d="M2 12H44L50 12L54 3L61 21L67 6L72 12H138"
      />
      <path
        class="pulse-line"
        pathLength="100"
        d="M2 12H44L50 12L54 3L61 21L67 6L72 12H138"
      />
    </svg>
  </button>
</template>
