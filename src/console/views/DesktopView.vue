<script setup lang="ts">
import { computed } from "vue";
import { t } from "../i18n";
import { snapshot } from "../store/engine";
import OfflineRow from "./OfflineRow.vue";
import ScreenCard from "./ScreenCard.vue";

const monitors = computed(() => snapshot.value?.monitors ?? []);
const offline = computed(() => snapshot.value?.offline ?? []);
const canvasCount = computed(() => monitors.value.filter((monitor) => monitor.canvas !== null).length);
</script>

<template>
  <section class="view" :aria-label="t('nav.desktop')">
    <header class="page-head">
      <h1 class="page-title">{{ t("nav.desktop") }}</h1>
    </header>
    <div class="view-scroll">
      <div class="metrics">
        <div class="metric">
          <span class="metric-label">{{ t("metric.screens") }}</span>
          <span class="metric-value">{{ monitors.length }}</span>
        </div>
        <div class="metric">
          <span class="metric-label">{{ t("metric.canvases") }}</span>
          <span class="metric-value">{{ canvasCount }}</span>
        </div>
        <div class="metric">
          <span class="metric-label">{{ t("metric.offline") }}</span>
          <span class="metric-value">{{ offline.length }}</span>
        </div>
      </div>

      <section class="section">
        <div class="section-head">
          <div class="section-title">
            <span>{{ t("section.screens") }}</span>
            <span class="section-count">{{ monitors.length }}</span>
          </div>
        </div>
        <div class="screen-grid">
          <ScreenCard v-for="monitor in monitors" :key="monitor.name" :monitor="monitor" />
        </div>
      </section>

      <section v-if="offline.length > 0" class="section">
        <div class="section-head">
          <div class="section-title">
            <span>{{ t("section.offline") }}</span>
            <span class="section-count">{{ offline.length }}</span>
          </div>
        </div>
        <div class="offline-list">
          <OfflineRow v-for="binding in offline" :key="binding.index" :binding="binding" />
        </div>
      </section>
    </div>
  </section>
</template>
