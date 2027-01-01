<script setup lang="ts">
import { computed } from "vue";
import type { MonitorState } from "../api/contract";
import { t, type MessageKey } from "../i18n";
import { openDialog } from "../store/ui";
import UiBadge from "../ui/UiBadge.vue";
import UiButton from "../ui/UiButton.vue";
import AppIcon from "../ui/AppIcon.vue";

const props = defineProps<{ monitor: MonitorState }>();

const displayName = computed(
  () => props.monitor.friendly || t("screen.fallbackName", { n: props.monitor.number }),
);

const meta = computed(() =>
  t("screen.meta", {
    width: props.monitor.width,
    height: props.monitor.height,
    scale: Math.round(props.monitor.scale * 100),
  }),
);

type StatusKey = "badge.unmounted" | "badge.running" | "badge.starting" | "badge.entryFailed";

const status = computed<{ key: StatusKey; tone: string; title?: string }>(() => {
  const canvas = props.monitor.canvas;
  if (!canvas) return { key: "badge.unmounted", tone: "unmounted" };
  if (canvas.state === "running") return { key: "badge.running", tone: "running" };
  if (canvas.state === "starting") return { key: "badge.starting", tone: "starting" };
  return { key: "badge.entryFailed", tone: "entryFailed", title: canvas.error ?? undefined };
});

const tag = computed<{ key: MessageKey; title?: string } | null>(() => {
  const pin = props.monitor.pin;
  if (!pin) return null;
  if (pin === "primary") return { key: "tag.follow" };
  if (pin === "device") return { key: "tag.pinned" };
  return { key: "tag.shared", title: props.monitor.target ?? undefined };
});

const bound = computed(() => props.monitor.bindingIndex !== null && props.monitor.set !== null);

function pickSet(): void {
  openDialog({ kind: "set-picker", monitor: props.monitor });
}

function unmount(): void {
  openDialog({ kind: "confirm-unmount", monitor: props.monitor });
}
</script>

<template>
  <article class="card screen-card">
    <div class="screen-top">
      <span class="screen-glyph"><AppIcon name="monitor" /></span>
      <div class="screen-info">
        <div class="screen-name-row">
          <span class="screen-name" :title="displayName">{{ displayName }}</span>
          <UiBadge v-if="monitor.primary" tone="accent">{{ t("badge.primary") }}</UiBadge>
          <UiBadge v-else tone="neutral">{{ t("badge.secondary") }}</UiBadge>
        </div>
        <div class="screen-meta">{{ meta }}</div>
      </div>
      <div
        class="screen-status"
        :class="`screen-status--${status.tone}`"
        :title="status.title"
      >
        <span class="dot" aria-hidden="true"></span>
        <span>{{ t(status.key) }}</span>
      </div>
    </div>

    <div class="set-panel" :class="{ 'is-empty': !monitor.set }">
      <AppIcon name="file" />
      <template v-if="monitor.set">
        <span class="set-path" :title="monitor.set">{{ monitor.set }}</span>
        <span v-if="tag" class="set-tag" :title="tag.title">{{ t(tag.key) }}</span>
      </template>
      <span v-else class="set-path">{{ t("screen.unmountedSet") }}</span>
    </div>

    <div class="card-actions">
      <UiButton variant="secondary" size="sm" @click="pickSet">
        {{ t(bound ? "action.changeSet" : "action.chooseSet") }}
      </UiButton>
      <UiButton v-if="monitor.bindingIndex !== null" variant="danger" size="sm" @click="unmount">
        {{ t("action.unmount") }}
      </UiButton>
    </div>
  </article>
</template>
