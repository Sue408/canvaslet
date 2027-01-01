<script setup lang="ts">
import { computed } from "vue";
import { t } from "../i18n";
import { snapshot } from "../store/engine";

const configState = computed(() => snapshot.value?.config.state ?? "ok");

const message = computed(() => {
  const config = snapshot.value?.config;
  if (!config || config.state === "ok") return "";
  const prefix = t(config.state === "invalid" ? "banner.invalid" : "banner.unavailable");
  return config.error ? t("banner.detail", { prefix, detail: config.error }) : prefix;
});
</script>

<template>
  <div
    v-if="message"
    class="status-banner"
    :class="`status-banner--${configState}`"
    role="status"
  >
    <span class="status-dot" aria-hidden="true"></span>
    <span class="status-text">{{ message }}</span>
  </div>
</template>
