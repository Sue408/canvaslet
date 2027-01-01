export const CHART_WIDTH = 360;
export const CHART_HEIGHT = 100;
export const CHART_WINDOW_MS = 60_000;
const PAD_X = 2;

export interface ChartPoint {
  at: number;
  value: number | null;
}

export interface ChartPaths {
  lines: string[];
  areas: string[];
  latest: { x: number; y: number } | null;
}

export interface ChartPercent {
  left: number;
  top: number;
}

const MULTIPLIERS = [1, 2, 2.5, 5];

export function niceRange(values: ReadonlyArray<number | null | undefined>, floor: number): number {
  let max = -Infinity;
  for (const value of values) {
    if (typeof value === "number" && Number.isFinite(value) && value > max) max = value;
  }
  if (!(max > floor)) return floor;
  let best = Infinity;
  for (let exponent = -3; exponent <= 9; exponent += 1) {
    const scale = 10 ** exponent;
    for (const multiplier of MULTIPLIERS) {
      const candidate = floor * multiplier * scale;
      if (candidate >= max && candidate < best) best = candidate;
    }
  }
  return Number.isFinite(best) ? best : max;
}

export function mapChartPoint(
  at: number,
  value: number,
  range: number,
  endAt: number,
): { x: number; y: number } {
  const startAt = endAt - CHART_WINDOW_MS;
  const ratio = Math.min(1, Math.max(0, (at - startAt) / CHART_WINDOW_MS));
  const x = PAD_X + ratio * (CHART_WIDTH - PAD_X * 2);
  const clamped = range > 0 ? Math.min(1, Math.max(0, value / range)) : 0;
  return { x, y: CHART_HEIGHT * (1 - clamped) };
}

export function latestPercent(latest: { x: number; y: number } | null): ChartPercent | null {
  if (!latest) return null;
  return {
    left: (latest.x / CHART_WIDTH) * 100,
    top: (latest.y / CHART_HEIGHT) * 100,
  };
}

function fmt(value: number): string {
  return value.toFixed(1);
}

function toPath(points: ReadonlyArray<{ x: number; y: number }>): string {
  return points
    .map((point, index) => `${index === 0 ? "M" : "L"}${fmt(point.x)},${fmt(point.y)}`)
    .join(" ");
}

export function buildChart(points: readonly ChartPoint[], range: number): ChartPaths {
  const lines: string[] = [];
  const areas: string[] = [];
  let latest: { x: number; y: number } | null = null;
  if (points.length === 0 || !(range > 0)) return { lines, areas, latest };

  const sorted = [...points].sort((a, b) => a.at - b.at);
  const endAt = sorted[sorted.length - 1].at;
  const startAt = endAt - CHART_WINDOW_MS;
  let segment: Array<{ x: number; y: number }> = [];

  const flush = () => {
    if (segment.length >= 2) {
      const line = toPath(segment);
      const first = segment[0];
      const last = segment[segment.length - 1];
      lines.push(line);
      areas.push(
        `${line} L${fmt(last.x)},${fmt(CHART_HEIGHT)} L${fmt(first.x)},${fmt(CHART_HEIGHT)} Z`,
      );
    }
    segment = [];
  };

  for (const point of sorted) {
    if (point.at < startAt) continue;
    if (point.value === null || !Number.isFinite(point.value)) {
      flush();
      continue;
    }
    const mapped = mapChartPoint(point.at, point.value, range, endAt);
    latest = mapped;
    segment.push(mapped);
  }
  flush();
  return { lines, areas, latest };
}
