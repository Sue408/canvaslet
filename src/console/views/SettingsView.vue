<script setup lang="ts">
import { computed, ref } from "vue";
import { t } from "../i18n";
import { setLang, setTheme, prefs, type Lang, type Theme } from "../prefs";
import { openFolder as openEngineFolder, setAutostart, snapshot } from "../store/engine";
import { toastError } from "../store/ui";
import AppIcon from "../ui/AppIcon.vue";
import UiButton from "../ui/UiButton.vue";
import UiSegmented from "../ui/UiSegmented.vue";
import UiSwitch from "../ui/UiSwitch.vue";

const autostartBusy = ref(false);

const themeOptions = computed(() => [
  { value: "dark", label: t("settings.dark") },
  { value: "light", label: t("settings.light") },
]);
const langOptions = [
  { value: "zh", label: "中文" },
  { value: "en", label: "English" },
];

const autostart = computed(() => snapshot.value?.autostart ?? false);
const configPath = computed(() => snapshot.value?.config.path ?? "");
const serviceRoot = computed(() => snapshot.value?.serviceRoot ?? "");
const logPath = computed(() => snapshot.value?.log.path ?? "");
const version = computed(() => snapshot.value?.version ?? "");

function onTheme(value: string): void {
  setTheme(value as Theme);
}

function onLang(value: string): void {
  setLang(value as Lang);
}

async function toggleAutostart(): Promise<void> {
  if (autostartBusy.value || !snapshot.value) return;
  autostartBusy.value = true;
  try {
    await setAutostart(!snapshot.value.autostart);
  } catch (error) {
    toastError(error);
  } finally {
    autostartBusy.value = false;
  }
}

async function open(target: "config" | "log"): Promise<void> {
  try {
    await openEngineFolder(target);
  } catch (error) {
    toastError(error);
  }
}
</script>

<template>
  <section class="view" :aria-label="t('nav.settings')">
    <header class="page-head">
      <h1 class="page-title">{{ t("nav.settings") }}</h1>
    </header>
    <div class="view-scroll">
      <div class="settings">
        <section class="card panel">
          <h2 class="panel-title">{{ t("settings.appearance") }}</h2>
          <div class="setting-row">
            <span class="setting-label">{{ t("settings.theme") }}</span>
            <div class="setting-controls">
              <UiSegmented
                :model-value="prefs.theme"
                :options="themeOptions"
                :aria-label="t('settings.theme')"
                @update:model-value="onTheme"
              />
            </div>
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("settings.language") }}</span>
            <div class="setting-controls">
              <UiSegmented
                :model-value="prefs.lang"
                :options="langOptions"
                :aria-label="t('settings.language')"
                @update:model-value="onLang"
              />
            </div>
          </div>
        </section>

        <section class="card panel">
          <h2 class="panel-title">{{ t("settings.startup") }}</h2>
          <div class="setting-row">
            <span class="setting-label">{{ t("settings.autostart") }}</span>
            <div class="setting-controls">
              <UiSwitch
                :checked="autostart"
                :label="t('settings.autostart')"
                :disabled="autostartBusy"
                @toggle="toggleAutostart"
              />
            </div>
          </div>
        </section>

        <section class="card panel">
          <h2 class="panel-title">{{ t("settings.engine") }}</h2>
          <div class="setting-row">
            <span class="setting-label">{{ t("settings.config") }}</span>
            <span class="setting-value" :title="configPath">{{ configPath }}</span>
            <UiButton
              variant="ghost"
              size="sm"
              icon-only
              :aria-label="t('settings.openConfigDir')"
              :title="t('settings.openConfigDir')"
              @click="open('config')"
            >
              <AppIcon name="folder" />
            </UiButton>
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("settings.serviceRoot") }}</span>
            <span class="setting-value" :title="serviceRoot">{{ serviceRoot }}</span>
            <span aria-hidden="true"></span>
          </div>
          <div class="setting-row">
            <span class="setting-label">{{ t("settings.logFile") }}</span>
            <span class="setting-value" :title="logPath">{{ logPath }}</span>
            <UiButton
              variant="ghost"
              size="sm"
              icon-only
              :aria-label="t('settings.openLogDir')"
              :title="t('settings.openLogDir')"
              @click="open('log')"
            >
              <AppIcon name="folder" />
            </UiButton>
          </div>
        </section>

        <section class="card panel">
          <h2 class="panel-title">{{ t("settings.about") }}</h2>
          <div class="setting-row">
            <span class="setting-label">Canvaslet</span>
            <span class="setting-value">v{{ version }}</span>
            <span aria-hidden="true"></span>
          </div>
        </section>
      </div>
    </div>
  </section>
</template>
