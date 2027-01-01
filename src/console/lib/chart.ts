const CHART_WIDTH = 360;
export const CHART_HEIGHT = 100;
export const CHART_WINDOW_MS = 60_000;
const PAD_X = 2;
const DECIMATE_BUCKETS = 180;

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

function toLinearPath(points: ReadonlyArray<{ x: number; y: number }>): string {
  return points
    .map((point, index) => `${index === 0 ? "M" : "L"}${fmt(point.x)},${fmt(point.y)}`)
    .join(" ");
}

function toSmoothPath(points: ReadonlyArray<{ x: number; y: number }>): string {
  const count = points.length;
  if (count <= 2) return toLinearPath(points);

  const dx = new Array<number>(count - 1);
  const slopes = new Array<number>(count - 1);
  for (let index = 0; index < count - 1; index += 1) {
    const step = points[index + 1].x - points[index].x;
    dx[index] = step;
    slopes[index] =
      step > 0 ? (points[index + 1].y - points[index].y) / step : 0;
  }

  const tangents = new Array<number>(count);
  tangents[0] = slopes[0];
  tangents[count - 1] = slopes[count - 2];
  for (let index = 1; index < count - 1; index += 1) {
    const left = slopes[index - 1];
    const right = slopes[index];
    if (left === 0 || right === 0 || left * right <= 0) {
      tangents[index] = 0;
      continue;
    }
    const h0 = dx[index - 1];
    const h1 = dx[index];
    const w1 = 2 * h1 + h0;
    const w2 = h1 + 2 * h0;
    tangents[index] = (w1 + w2) / (w1 / left + w2 / right);
  }

  const parts: string[] = [`M${fmt(points[0].x)},${fmt(points[0].y)}`];
  for (let index = 0; index < count - 1; index += 1) {
    const start = points[index];
    const end = points[index + 1];
    const step = dx[index];
    if (step <= 0) {
      parts.push(`L${fmt(end.x)},${fmt(end.y)}`);
      continue;
    }
    const third = step / 3;
    const c1x = start.x + third;
    const c1y = start.y + tangents[index] * third;
    const c2x = end.x - third;
    const c2y = end.y - tangents[index + 1] * third;
    parts.push(
      `C${fmt(c1x)},${fmt(c1y)} ${fmt(c2x)},${fmt(c2y)} ${fmt(end.x)},${fmt(end.y)}`,
    );
  }
  return parts.join(" ");
}

function decimateSegment(
  points: ReadonlyArray<{ x: number; y: number }>,
): ReadonlyArray<{ x: number; y: number }> {
  const count = points.length;
  if (count <= DECIMATE_BUCKETS * 2 + 2) return points;
  const first = points[0];
  const last = points[count - 1];
  const span = last.x - first.x;
  if (!(span > 0)) return [first, last];
  const low = new Int32Array(DECIMATE_BUCKETS).fill(-1);
  const high = new Int32Array(DECIMATE_BUCKETS).fill(-1);
  for (let index = 0; index < count; index += 1) {
    const raw = Math.floor(((points[index].x - first.x) / span) * DECIMATE_BUCKETS);
    const bucket = Math.min(DECIMATE_BUCKETS - 1, Math.max(0, raw));
    if (low[bucket] < 0 || points[index].y < points[low[bucket]].y) {
      low[bucket] = index;
    }
    if (high[bucket] < 0 || points[index].y > points[high[bucket]].y) {
      high[bucket] = index;
    }
  }
  const selected = new Set<number>([0, count - 1]);
  for (let bucket = 0; bucket < DECIMATE_BUCKETS; bucket += 1) {
    if (low[bucket] >= 0) selected.add(low[bucket]);
    if (high[bucket] >= 0) selected.add(high[bucket]);
  }
  return Array.from(selected)
    .sort((a, b) => a - b)
    .map((index) => points[index]);
}

export function buildChart(points: readonly ChartPoint[], range: number): ChartPaths {
  const lines: string[] = [];
  const areas: string[] = [];
  let latest: { x: number; y: number } | null = null;
  if (points.length === 0 || !(range > 0)) return { lines, areas, latest };

  let needsSort = false;
  for (let index = 1; index < points.length; index += 1) {
    if (points[index].at < points[index - 1].at) {
      needsSort = true;
      break;
    }
  }
  const sorted = needsSort ? [...points].sort((a, b) => a.at - b.at) : points;
  const endAt = sorted[sorted.length - 1].at;
  const startAt = endAt - CHART_WINDOW_MS;
  let segment: Array<{ x: number; y: number }> = [];

  const flush = () => {
    if (segment.length >= 2) {
      const render = decimateSegment(segment);
      const line = toSmoothPath(render);
      const first = render[0];
      const last = render[render.length - 1];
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
