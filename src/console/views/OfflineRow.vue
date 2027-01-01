<script setup lang="ts">
import type { BindingState } from "../api/contract";
import { t } from "../i18n";
import { openDialog } from "../store/ui";
import AppIcon from "../ui/AppIcon.vue";
import UiBadge from "../ui/UiBadge.vue";
import UiButton from "../ui/UiButton.vue";

const props = defineProps<{ binding: BindingState }>();

function reassign(): void {
  openDialog({ kind: "screen-picker", binding: props.binding });
}

function remove(): void {
  openDialog({ kind: "confirm-remove-binding", binding: props.binding });
}
</script>

<template>
  <div class="offline-row">
    <span class="offline-glyph"><AppIcon name="monitor" /></span>
    <div class="offline-info">
      <div class="offline-name-row">
        <span class="offline-name" :title="binding.target">{{ binding.target }}</span>
        <UiBadge tone="warning">{{ t("badge.offline") }}</UiBadge>
      </div>
      <div class="offline-path" :title="binding.set">{{ binding.set }}</div>
    </div>
    <div class="offline-actions">
      <UiButton variant="secondary" size="sm" @click="reassign">
        {{ t("action.reassign") }}
      </UiButton>
      <UiButton variant="danger" size="sm" @click="remove">{{ t("action.remove") }}</UiButton>
    </div>
  </div>
</template>
