<script setup lang="ts">
import { computed } from "vue";
import { t } from "../i18n";
import { niceRange, type ChartPoint } from "../lib/chart";
import { formatCpu, formatGpu, formatMemMb } from "../lib/format";
import { resources } from "../store/engine";
import MetricChart from "./MetricChart.vue";

const samples = computed(() => resources.value);
const latest = computed(() => {
  const list = samples.value;
  return list.length > 0 ? list[list.length - 1] : null;
});
const cpuValue = computed(() => (latest.value ? formatCpu(latest.value.cpu) : "—"));
const memValue = computed(() => (latest.value ? formatMemMb(latest.value.memMb) : "—"));
const gpuValue = computed(() => (latest.value ? formatGpu(latest.value.gpu) : "—"));
const hasGpu = computed(() => latest.value !== null && latest.value.gpu !== null);

const cpuPoints = computed<ChartPoint[]>(() =>
  samples.value.map((sample) => ({ at: sample.at, value: sample.cpu })),
);
const memPoints = computed<ChartPoint[]>(() =>
  samples.value.map((sample) => ({ at: sample.at, value: sample.memMb })),
);
const gpuPoints = computed<ChartPoint[]>(() =>
  samples.value.map((sample) => ({ at: sample.at, value: sample.gpu })),
);

const cpuRange = computed(() => niceRange(samples.value.map((sample) => sample.cpu), 0.3));
const memRange = computed(() => niceRange(samples.value.map((sample) => sample.memMb), 256));
const gpuRange = computed(() => niceRange(samples.value.map((sample) => sample.gpu), 2));
</script>

<template>
  <section class="view" :aria-label="t('nav.performance')">
    <header class="page-head">
      <h1 class="page-title">{{ t("nav.performance") }}</h1>
    </header>
    <div class="view-scroll">
      <div class="metrics perf-metrics">
        <div class="metric">
          <span class="metric-label">CPU</span>
          <span class="metric-value">
            {{ cpuValue }}{{ latest ? " " : "" }}<span v-if="latest" class="metric-unit">core</span>
          </span>
        </div>
        <div class="metric">
          <span class="metric-label">{{ t("perf.memory") }}</span>
          <span class="metric-value">
            {{ memValue }}{{ latest ? " " : "" }}<span v-if="latest" class="metric-unit">MB</span>
          </span>
        </div>
        <div class="metric">
          <span class="metric-label">GPU 3D</span>
          <span class="metric-value">
            {{ gpuValue }}{{ hasGpu ? " " : "" }}<span v-if="hasGpu" class="metric-unit">%</span>
          </span>
        </div>
      </div>

      <div class="chart-grid">
        <MetricChart kind="cpu" :points="cpuPoints" :range="cpuRange" />
        <MetricChart kind="memory" :points="memPoints" :range="memRange" />
        <MetricChart kind="gpu" :points="gpuPoints" :range="gpuRange" />
      </div>
    </div>
  </section>
</template>
