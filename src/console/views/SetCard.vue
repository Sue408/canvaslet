<script setup lang="ts">
import { computed } from "vue";
import type { LibrarySet } from "../api/contract";
import { t } from "../i18n";
import { formatRelative } from "../lib/format";
import AppIcon from "../ui/AppIcon.vue";
import UiBadge from "../ui/UiBadge.vue";
import UiButton from "../ui/UiButton.vue";

const props = defineProps<{ set: LibrarySet }>();
const emit = defineEmits<{ open: []; delete: [] }>();

const badgeTone = computed(() => {
  if (props.set.state === "in_use") return "accent" as const;
  if (props.set.state === "pending") return "warning" as const;
  return "neutral" as const;
});

const badgeKey = computed(() => {
  if (props.set.state === "in_use") return "badge.inUse" as const;
  if (props.set.state === "pending") return "badge.pending" as const;
  return "badge.unused" as const;
});

const updated = computed(() => t("library.updated", { time: formatRelative(props.set.updatedAt, t) }));
</script>

<template>
  <article class="card set-card">
    <div class="set-card-head">
      <span class="set-glyph"><AppIcon name="folder" /></span>
      <div class="set-info">
        <div class="set-name-row">
          <span class="set-name" :title="set.name">{{ set.name }}</span>
          <UiBadge :tone="badgeTone">{{ t(badgeKey) }}</UiBadge>
        </div>
        <div class="set-entry" :title="set.entry">{{ set.entry }}</div>
      </div>
    </div>
    <div class="set-card-foot">
      <span>{{ updated }}</span>
      <div class="actions">
        <UiButton
          variant="ghost"
          size="sm"
          icon-only
          :aria-label="t('action.openFolder')"
          :title="t('action.openFolder')"
          @click="emit('open')"
        >
          <AppIcon name="external" />
        </UiButton>
        <UiButton
          variant="ghost"
          size="sm"
          icon-only
          danger
          :aria-label="t('action.delete')"
          :title="t('action.delete')"
          @click="emit('delete')"
        >
          <AppIcon name="trash" />
        </UiButton>
      </div>
    </div>
  </article>
</template>
