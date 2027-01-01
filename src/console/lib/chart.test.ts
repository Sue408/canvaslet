import { describe, expect, it } from "vitest";
import {
  buildChart,
  CHART_WINDOW_MS,
  latestPercent,
  mapChartPoint,
  niceRange,
  type ChartPoint,
} from "./chart";

describe("niceRange", () => {
  it("returns the floor when values are below it or empty", () => {
    expect(niceRange([], 0.3)).toBe(0.3);
    expect(niceRange([null, undefined, null], 2)).toBe(2);
    expect(niceRange([0.1, 0.29], 0.3)).toBe(0.3);
    expect(niceRange([0.3], 0.3)).toBe(0.3);
  });

  it("follows the 1 / 2 / 2.5 / 5 multiplier sequence", () => {
    expect(niceRange([0.31], 0.3)).toBe(0.6);
    expect(niceRange([0.7], 0.3)).toBe(0.75);
    expect(niceRange([1.4], 0.3)).toBe(1.5);
    expect(niceRange([256.1], 256)).toBe(512);
    expect(niceRange([600], 256)).toBe(640);
    expect(niceRange([1200], 256)).toBe(1280);
    expect(niceRange([2.1], 2)).toBe(4);
    expect(niceRange([4.1], 2)).toBe(5);
    expect(niceRange([11], 2)).toBe(20);
  });

  it("steps across orders of magnitude", () => {
    expect(niceRange([0.31], 0.3)).toBeLessThan(1);
    expect(niceRange([9.1], 2)).toBe(10);
    expect(niceRange([3.2], 0.3)).toBe(6);
    expect(niceRange([31], 0.3)).toBe(60);
  });

  it("ignores non-finite values", () => {
    expect(niceRange([Number.NaN, Number.POSITIVE_INFINITY, 0.4], 0.3)).toBe(0.6);
  });
});

describe("mapChartPoint", () => {
  const endAt = 1_000_000;

  it("maps time onto the fixed 60 second window with right alignment", () => {
    expect(mapChartPoint(endAt, 0.15, 0.3, endAt).x).toBe(358);
    expect(mapChartPoint(endAt - CHART_WINDOW_MS, 0.15, 0.3, endAt).x).toBe(2);
    expect(mapChartPoint(endAt - CHART_WINDOW_MS / 2, 0.15, 0.3, endAt).x).toBe(180);
    expect(mapChartPoint(endAt - 55_000, 0.15, 0.3, endAt).x).toBeCloseTo(31.667, 3);
  });

  it("maps value to the 0..100 vertical range and clamps", () => {
    expect(mapChartPoint(endAt, 0, 0.3, endAt).y).toBe(100);
    expect(mapChartPoint(endAt, 0.3, 0.3, endAt).y).toBe(0);
    expect(mapChartPoint(endAt, 0.15, 0.3, endAt).y).toBe(50);
    expect(mapChartPoint(endAt, 9, 0.3, endAt).y).toBe(0);
    expect(mapChartPoint(endAt, -1, 0.3, endAt).y).toBe(100);
  });
});

describe("latestPercent", () => {
  it("returns null without a latest point", () => {
    expect(latestPercent(null)).toBeNull();
  });

  it("maps chart coordinates to percentages of the plot area", () => {
    expect(latestPercent({ x: 0, y: 0 })).toEqual({ left: 0, top: 0 });
    expect(latestPercent({ x: 180, y: 50 })).toEqual({ left: 50, top: 50 });
    const right = latestPercent({ x: 358, y: 100 });
    expect(right).not.toBeNull();
    expect(right!.left).toBeCloseTo(99.444, 3);
    expect(right!.top).toBe(100);
    const left = latestPercent({ x: 2, y: 25 });
    expect(left!.left).toBeCloseTo(0.556, 3);
    expect(left!.top).toBe(25);
  });
});

describe("buildChart", () => {
  const endAt = 1_000_000;
  const point = (offsetMs: number, value: number | null): ChartPoint => ({
    at: endAt - offsetMs,
    value,
  });

  it("returns empty geometry for no data or all-null data", () => {
    expect(buildChart([], 2)).toEqual({ lines: [], areas: [], latest: null });
    expect(buildChart([point(30_000, null), point(20_000, null)], 2)).toEqual({
      lines: [],
      areas: [],
      latest: null,
    });
  });

  it("draws only the latest point for a single sample", () => {
    const geometry = buildChart([point(10_000, 1)], 2);
    expect(geometry.lines).toEqual([]);
    expect(geometry.areas).toEqual([]);
    expect(geometry.latest).toEqual(mapChartPoint(endAt - 10_000, 1, 2, endAt - 10_000));
  });

  it("builds line and closed area paths for a segment", () => {
    const geometry = buildChart([point(30_000, 1), point(0, 2)], 2);
    expect(geometry.lines).toHaveLength(1);
    expect(geometry.areas).toHaveLength(1);
    expect(geometry.lines[0]).toBe("M180.0,50.0 L358.0,0.0");
    expect(geometry.areas[0]).toBe("M180.0,50.0 L358.0,0.0 L358.0,100.0 L180.0,100.0 Z");
    expect(geometry.latest).toEqual({ x: 358, y: 0 });
  });

  it("breaks the line at null values without connecting across the gap", () => {
    const geometry = buildChart(
      [point(40_000, 1), point(30_000, 1.5), point(20_000, null), point(10_000, 1), point(0, 2)],
      2,
    );
    expect(geometry.lines).toHaveLength(2);
    expect(geometry.areas).toHaveLength(2);
    expect(geometry.lines[0].startsWith("M120.7,")).toBe(true);
    expect(geometry.lines[1].startsWith("M298.7,")).toBe(true);
    expect(geometry.latest).toEqual({ x: 358, y: 0 });
  });

  it("does not connect two isolated points separated by null", () => {
    const geometry = buildChart([point(30_000, 1), point(20_000, null), point(0, 2)], 2);
    expect(geometry.lines).toEqual([]);
    expect(geometry.areas).toEqual([]);
    expect(geometry.latest).toEqual({ x: 358, y: 0 });
  });

  it("keeps the last valid point as latest when trailing samples are null", () => {
    const geometry = buildChart([point(20_000, 1), point(10_000, 1.5), point(0, null)], 2);
    expect(geometry.lines).toHaveLength(1);
    expect(geometry.latest).toEqual(mapChartPoint(endAt - 10_000, 1.5, 2, endAt));
  });

  it("drops samples older than the 60 second window", () => {
    const geometry = buildChart([point(70_000, 2), point(30_000, 1), point(0, 2)], 2);
    expect(geometry.lines[0]).toBe("M180.0,50.0 L358.0,0.0");
  });

  it("smooths multi-point segments with monotone cubic curves", () => {
    const geometry = buildChart([point(30_000, 1), point(20_000, 1.5), point(0, 2)], 2);
    expect(geometry.lines).toHaveLength(1);
    expect(geometry.lines[0].startsWith("M180.0,50.0 C")).toBe(true);
    expect(geometry.lines[0].endsWith(" 358.0,0.0")).toBe(true);
    expect(geometry.areas[0].startsWith(geometry.lines[0])).toBe(true);
    expect(geometry.areas[0].endsWith(" L358.0,100.0 L180.0,100.0 Z")).toBe(true);
    expect(geometry.latest).toEqual({ x: 358, y: 0 });
  });

  it("keeps peaks and curve control points inside the value range", () => {
    const geometry = buildChart(
      [point(30_000, 0), point(20_000, 2), point(10_000, 0), point(0, 0.5)],
      2,
    );
    const path = geometry.lines[0];
    expect(path).toContain("239.3,0.0");
    expect(path).toContain("298.7,100.0");
    const numbers = (path.match(/-?\d+(?:\.\d+)?/g) ?? []).map(Number);
    expect(numbers.length % 2).toBe(0);
    for (let index = 0; index < numbers.length; index += 2) {
      expect(numbers[index]).toBeGreaterThanOrEqual(0);
      expect(numbers[index]).toBeLessThanOrEqual(360);
      expect(numbers[index + 1]).toBeGreaterThanOrEqual(0);
      expect(numbers[index + 1]).toBeLessThanOrEqual(100);
    }
    expect(geometry.latest).toEqual(mapChartPoint(endAt, 0.5, 2, endAt));
  });

  it("smooths each segment independently across null gaps", () => {
    const geometry = buildChart(
      [
        point(40_000, 1),
        point(35_000, 1.2),
        point(30_000, 0.9),
        point(20_000, null),
        point(12_000, 1),
        point(6_000, 1.4),
        point(0, 0.8),
      ],
      2,
    );
    expect(geometry.lines).toHaveLength(2);
    expect(geometry.lines.every((line) => line.includes(" C"))).toBe(true);
    expect(geometry.areas).toHaveLength(2);
    expect(geometry.areas[0].startsWith(geometry.lines[0])).toBe(true);
    expect(geometry.areas[1].startsWith(geometry.lines[1])).toBe(true);
  });

  it("decimates dense series while preserving spikes and the latest point", () => {
    const count = 1800;
    const step = CHART_WINDOW_MS / count;
    const dense: ChartPoint[] = [];
    let spikeAt = -1;
    for (let index = 0; index < count; index += 1) {
      const at = endAt - (count - 1 - index) * step;
      const value = index === 900 ? 1.9 : 0.2 + (index % 17) * 0.01;
      if (index === 900) spikeAt = at;
      dense.push({ at, value });
    }
    const geometry = buildChart(dense, 2);
    const path = geometry.lines[0];
    expect(path.split("C").length - 1).toBeLessThanOrEqual(362);
    const spike = mapChartPoint(spikeAt, 1.9, 2, endAt);
    expect(path).toContain(`${spike.x.toFixed(1)},${spike.y.toFixed(1)}`);
    const lastValue = dense[dense.length - 1].value as number;
    expect(path.endsWith(fmtPoint(lastValue))).toBe(true);
    expect(geometry.latest).toEqual(mapChartPoint(endAt, lastValue, 2, endAt));
  });
});

function fmtPoint(value: number): string {
  const mapped = mapChartPoint(1_000_000, value, 2, 1_000_000);
  return `${mapped.x.toFixed(1)},${mapped.y.toFixed(1)}`;
}
