import { afterEach, describe, expect, it, vi } from "vitest";
import { createMockApi } from "./mock";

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
  it("samples at 4Hz and keeps a 240 point ring", async () => {
    const intervals = installMockWindow();
    const api = createMockApi();
    expect(intervals.map((item) => item.ms)).toContain(250);

    const initial = await api.snapshot();
    expect(initial.resources).toHaveLength(240);
    expect(initial.resources[1].at - initial.resources[0].at).toBe(250);

    const received: number[] = [];
    await api.onResources((sample) => received.push(sample.at));
    const tick = intervals.find((item) => item.ms === 250);
    expect(tick).toBeDefined();
    tick!.callback();
    expect(received).toHaveLength(1);

    const next = await api.snapshot();
    expect(next.resources).toHaveLength(240);
    expect(next.resources[239].at).toBe(received[0]);
    expect(next.resources[0].at).toBeGreaterThan(initial.resources[0].at);
  });
});
