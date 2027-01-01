<script setup lang="ts">
import { computed, ref } from "vue";
import type { BindingState } from "../api/contract";
import { t } from "../i18n";
import { errorText, normalizeError } from "../lib/errors";
import { retargetBinding, snapshot } from "../store/engine";
import { closeDialog } from "../store/ui";
import AppIcon from "../ui/AppIcon.vue";
import UiBadge from "../ui/UiBadge.vue";
import UiButton from "../ui/UiButton.vue";
import UiDialog from "../ui/UiDialog.vue";

const props = defineProps<{ binding: BindingState }>();

const monitors = computed(() => snapshot.value?.monitors ?? []);
const selected = ref<string | null>(null);
const errorMessage = ref<string | null>(null);
const busy = ref(false);

async function confirm(): Promise<void> {
  if (!selected.value || busy.value) return;
  busy.value = true;
  errorMessage.value = null;
  try {
    await retargetBinding(props.binding.index, selected.value);
    closeDialog();
  } catch (error) {
    errorMessage.value = errorText(normalizeError(error), t);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <UiDialog :title="t('dialog.screenPicker.title')" :busy="busy" @close="closeDialog">
    <div class="picker-list">
      <button
        v-for="monitor in monitors"
        :key="monitor.name"
        class="picker-item"
        :class="{ 'is-selected': selected === monitor.name }"
        type="button"
        :aria-pressed="selected === monitor.name"
        @click="selected = monitor.name"
      >
        <span class="picker-glyph"><AppIcon name="monitor" /></span>
        <span class="picker-info">
          <span class="picker-name-row">
            <span class="picker-name">
              {{ monitor.friendly || t("screen.fallbackName", { n: monitor.number }) }}
            </span>
            <UiBadge v-if="monitor.primary" tone="accent">{{ t("badge.primary") }}</UiBadge>
          </span>
          <span class="picker-entry">
            {{ monitor.set || t("screen.unmountedSet") }} · {{ monitor.name }}
          </span>
        </span>
      </button>
    </div>

    <p v-if="errorMessage" class="dialog-error" role="alert">{{ errorMessage }}</p>

    <template #footer>
      <UiButton variant="ghost" :disabled="busy" @click="closeDialog">
        {{ t("action.cancel") }}
      </UiButton>
      <UiButton variant="secondary" :disabled="!selected || busy" @click="confirm">
        {{ t("action.confirm") }}
      </UiButton>
    </template>
  </UiDialog>
</template>
