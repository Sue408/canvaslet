<script setup lang="ts">
import { computed } from "vue";
import { t } from "../i18n";
import { buildChart, latestPercent, type ChartPoint } from "../lib/chart";
import { formatAxis, formatRange, type MetricKind } from "../lib/format";

const props = defineProps<{ kind: MetricKind; points: ChartPoint[]; range: number }>();

const colorClass = computed(() => (props.kind === "cpu" ? "c1" : props.kind === "memory" ? "c2" : "c3"));
const paths = computed(() => buildChart(props.points, props.range));
const latestDot = computed(() => {
  const percent = latestPercent(paths.value.latest);
  return percent ? { left: `${percent.left}%`, top: `${percent.top}%` } : null;
});
const title = computed(() => {
  if (props.kind === "cpu") return "CPU";
  if (props.kind === "memory") return t("perf.memory");
  return "GPU 3D";
});
const ariaLabel = computed(() => {
  if (props.kind === "cpu") return t("perf.cpuChart");
  if (props.kind === "memory") return t("perf.memoryChart");
  return t("perf.gpuChart");
});
const rangeText = computed(() => formatRange(props.kind, props.range));
const tickLabels = computed(() =>
  [props.range, props.range / 2, 0].map((value) => formatAxis(props.kind, value)),
);
</script>

<template>
  <article class="card chart-card" :class="{ wide: kind === 'cpu' }">
    <div class="chart-head">
      <span class="chart-title">{{ title }}</span>
      <span class="chart-range">{{ rangeText }}</span>
    </div>
    <div class="chart-plot">
      <div class="y-axis" aria-hidden="true">
        <span v-for="(label, index) in tickLabels" :key="index">{{ label }}</span>
      </div>
      <div class="plot">
        <svg
          class="chart"
          viewBox="0 0 360 100"
          preserveAspectRatio="none"
          role="img"
          :aria-label="ariaLabel"
        >
          <g class="grid">
            <line x1="0" y1="0" x2="360" y2="0" />
            <line x1="0" y1="50" x2="360" y2="50" />
            <line x1="0" y1="100" x2="360" y2="100" />
          </g>
          <path
            v-for="(path, index) in paths.areas"
            :key="`area-${index}`"
            class="area"
            :class="colorClass"
            :d="path"
          />
          <path
            v-for="(path, index) in paths.lines"
            :key="`line-${index}`"
            class="line"
            :class="colorClass"
            :d="path"
          />
        </svg>
        <span
          v-if="latestDot"
          class="chart-dot"
          :class="colorClass"
          :style="latestDot"
          aria-hidden="true"
        ></span>
      </div>
    </div>
    <div class="chart-axis">
      <span>-60s</span><span>-30s</span><span>{{ t("perf.now") }}</span>
    </div>
  </article>
</template>
