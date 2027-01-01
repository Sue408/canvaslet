<script setup lang="ts">
import { computed, ref } from "vue";
import type { MonitorState } from "../api/contract";
import { t } from "../i18n";
import { setScreenSet, snapshot } from "../store/engine";
import { closeDialog, toastError } from "../store/ui";
import AppIcon from "../ui/AppIcon.vue";
import EmptyState from "../ui/EmptyState.vue";
import UiBadge from "../ui/UiBadge.vue";
import UiButton from "../ui/UiButton.vue";
import UiDialog from "../ui/UiDialog.vue";

const props = defineProps<{ monitor: MonitorState }>();

const library = computed(() => snapshot.value?.library ?? []);
const selected = ref<string | null>(
  props.monitor.set && library.value.some((item) => item.entry === props.monitor.set)
    ? props.monitor.set
    : null,
);
const busy = ref(false);

function stateKey(state: "in_use" | "pending" | "unused"): "badge.inUse" | "badge.pending" | "badge.unused" {
  if (state === "in_use") return "badge.inUse";
  if (state === "pending") return "badge.pending";
  return "badge.unused";
}

function stateTone(state: "in_use" | "pending" | "unused"): "accent" | "warning" | "neutral" {
  if (state === "in_use") return "accent";
  if (state === "pending") return "warning";
  return "neutral";
}

async function choose(): Promise<void> {
  if (!selected.value || busy.value) return;
  busy.value = true;
  try {
    await setScreenSet(props.monitor.name, selected.value);
    closeDialog();
  } catch (error) {
    toastError(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <UiDialog :title="t('dialog.setPicker.title')" :busy="busy" @close="closeDialog">
    <EmptyState
      v-if="library.length === 0"
      icon="folder"
      :title="t('components.emptyTitle')"
      :hint="t('components.emptyHint')"
    />
    <div v-else class="picker-list">
      <button
        v-for="item in library"
        :key="item.entry"
        class="picker-item"
        :class="{ 'is-selected': selected === item.entry }"
        type="button"
        :aria-pressed="selected === item.entry"
        :title="item.entry"
        @click="selected = item.entry"
      >
        <span class="picker-glyph"><AppIcon name="folder" /></span>
        <span class="picker-info">
          <span class="picker-name-row">
            <span class="picker-name">{{ item.name }}</span>
            <UiBadge :tone="stateTone(item.state)">{{ t(stateKey(item.state)) }}</UiBadge>
          </span>
          <span class="picker-entry">{{ item.entry }}</span>
        </span>
      </button>
    </div>

    <template #footer>
      <UiButton variant="ghost" :disabled="busy" @click="closeDialog">
        {{ t("action.cancel") }}
      </UiButton>
      <UiButton variant="secondary" :disabled="!selected || busy" @click="choose">
        {{ t("action.confirm") }}
      </UiButton>
    </template>
  </UiDialog>
</template>
