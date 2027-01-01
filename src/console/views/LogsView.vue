<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { t } from "../i18n";
import { collectModules, copyLogText, filterLogs, type LogLevelFilter } from "../lib/logs";
import { clearLogs, logs } from "../store/engine";
import { toast, toastError, ui } from "../store/ui";
import AppIcon from "../ui/AppIcon.vue";
import UiButton from "../ui/UiButton.vue";
import UiSearch from "../ui/UiSearch.vue";
import UiSelect from "../ui/UiSelect.vue";

const levelOptions: Array<{ value: LogLevelFilter; key: "logs.all" | "logs.info" | "logs.warn" | "logs.error" }> = [
  { value: "all", key: "logs.all" },
  { value: "info", key: "logs.info" },
  { value: "warn", key: "logs.warn" },
  { value: "error", key: "logs.error" },
];

const panel = ref<HTMLElement | null>(null);
const clearing = ref(false);

const modules = computed(() => collectModules(logs.value));
const moduleOptions = computed(() => [
  { value: "", label: t("logs.allModules") },
  ...modules.value.map((name) => ({ value: name, label: name })),
]);
const visible = computed(() =>
  filterLogs(logs.value, { level: ui.logLevel, module: ui.logModule, query: ui.logQuery }),
);

watch(modules, (list) => {
  if (ui.logModule && !list.includes(ui.logModule)) ui.logModule = "";
});

function isNearBottom(element: HTMLElement): boolean {
  return element.scrollHeight - element.scrollTop - element.clientHeight <= 24;
}

function scrollToBottom(): void {
  const element = panel.value;
  if (element) element.scrollTop = element.scrollHeight;
}

function onScroll(): void {
  const element = panel.value;
  if (element) ui.logFollow = isNearBottom(element);
}

onMounted(async () => {
  await nextTick();
  ui.logFollow = true;
  scrollToBottom();
});

watch(
  [() => logs.value.length, () => visible.value.length],
  async () => {
    if (!ui.logFollow) return;
    await nextTick();
    scrollToBottom();
  },
);

async function copyVisible(): Promise<void> {
  if (visible.value.length === 0) return;
  try {
    await navigator.clipboard.writeText(copyLogText(visible.value));
    toast("success", t("toast.copied"));
  } catch {
    toast("error", t("toast.copyFailed"));
  }
}

async function clear(): Promise<void> {
  if (clearing.value || logs.value.length === 0) return;
  clearing.value = true;
  try {
    await clearLogs();
    toast("success", t("toast.logsCleared"));
  } catch (error) {
    toastError(error);
  } finally {
    clearing.value = false;
  }
}
</script>

<template>
  <section class="view view--fill" :aria-label="t('nav.logs')">
    <header class="page-head">
      <h1 class="page-title">{{ t("nav.logs") }}</h1>
      <div class="page-actions">
        <UiButton
          variant="secondary"
          size="sm"
          :disabled="visible.length === 0"
          @click="copyVisible"
        >
          <AppIcon name="copy" />{{ t("action.copy") }}
        </UiButton>
        <UiButton
          variant="danger"
          size="sm"
          :disabled="logs.length === 0 || clearing"
          @click="clear"
        >
          {{ t("action.clear") }}
        </UiButton>
      </div>
    </header>
    <div class="view-scroll">
      <div class="log-toolbar">
        <div class="chips" role="group" :aria-label="t('aria.logLevel')">
          <button
            v-for="option in levelOptions"
            :key="option.value"
            class="chip"
            :class="{ 'is-active': ui.logLevel === option.value }"
            type="button"
            :aria-pressed="ui.logLevel === option.value"
            @click="ui.logLevel = option.value"
          >
            {{ t(option.key) }}
          </button>
        </div>
        <UiSelect
          v-model="ui.logModule"
          :options="moduleOptions"
          :aria-label="t('aria.moduleFilter')"
        />
        <UiSearch
          v-model="ui.logQuery"
          :label="t('logs.search')"
          :placeholder="t('logs.searchPlaceholder')"
        />
      </div>

      <div
        ref="panel"
        class="log-panel"
        role="log"
        :aria-label="t('aria.engineLog')"
        @scroll="onScroll"
      >
        <div
          v-for="entry in visible"
          :key="entry.seq"
          class="log-row"
          :data-level="entry.level.toLowerCase()"
        >
          <span class="log-time">{{ entry.time }}</span>
          <span class="log-level" :class="entry.level.toLowerCase()">{{ entry.level }}</span>
          <span class="log-module" :title="`[${entry.module}]`">[{{ entry.module }}]</span>
          <span class="log-text" :title="entry.text">{{ entry.text }}</span>
        </div>
        <div v-if="visible.length === 0" class="log-empty">{{ t("logs.empty") }}</div>
      </div>
    </div>
  </section>
</template>
