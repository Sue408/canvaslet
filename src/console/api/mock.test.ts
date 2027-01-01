import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createMockApi,
  MOCK_RESOURCE_INTERVAL_MS,
  MOCK_RESOURCE_LIMIT,
} from "./mock";

interface RecordedInterval {
  callback: () => void;
  ms: number;
}

function installMockWindow(): RecordedInterval[] {
  const intervals: RecordedInterval[] = [];
  vi.stubGlobal("window", {
    location: { search: "" },
    setInterval: (callback: () => void, ms: number) => {
      intervals.push({ callback, ms });
      return intervals.length;
    },
    addEventListener: vi.fn(),
  });
  return intervals;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("mock resources", () => {
  it("samples at 30Hz and keeps an 1800 point ring", async () => {
    const intervals = installMockWindow();
    const api = createMockApi();
    expect(MOCK_RESOURCE_LIMIT).toBe(1800);
    expect(MOCK_RESOURCE_INTERVAL_MS).toBeCloseTo(33.333, 3);
    expect(intervals.map((item) => item.ms)).toContain(MOCK_RESOURCE_INTERVAL_MS);

    const initial = await api.snapshot();
    expect(initial.resources).toHaveLength(MOCK_RESOURCE_LIMIT);
    expect(initial.resources[1].at - initial.resources[0].at).toBeCloseTo(
      MOCK_RESOURCE_INTERVAL_MS,
      2,
    );

    const received: number[] = [];
    await api.onResources((sample) => received.push(sample.at));
    const tick = intervals.find((item) => item.ms === MOCK_RESOURCE_INTERVAL_MS);
    expect(tick).toBeDefined();
    tick!.callback();
    expect(received).toHaveLength(1);

    const next = await api.snapshot();
    expect(next.resources).toHaveLength(MOCK_RESOURCE_LIMIT);
    expect(next.resources[MOCK_RESOURCE_LIMIT - 1].at).toBe(received[0]);
    expect(next.resources[0].at).toBeGreaterThan(initial.resources[0].at);
  });
});
