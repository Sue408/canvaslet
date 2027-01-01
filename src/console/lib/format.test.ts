import { afterEach, describe, expect, it } from "vitest";
import { t } from "../i18n";
import { prefs } from "../prefs";
import {
  formatAxis,
  formatCpu,
  formatDate,
  formatGpu,
  formatMemMb,
  formatRange,
  formatRelative,
} from "./format";

afterEach(() => {
  prefs.lang = "zh";
});

describe("metric formatters", () => {
  it("formats metrics and falls back to a dash", () => {
    expect(formatCpu(0.1234)).toBe("0.12");
    expect(formatCpu(null)).toBe("—");
    expect(formatCpu(undefined)).toBe("—");
    expect(formatMemMb(163.6)).toBe("164");
    expect(formatMemMb(null)).toBe("—");
    expect(formatGpu(0.46)).toBe("0.5");
    expect(formatGpu(null)).toBe("—");
  });

  it("formats axis ticks and ranges per chart kind", () => {
    expect(formatAxis("cpu", 0)).toBe("0");
    expect(formatAxis("cpu", 0.6)).toBe("0.60");
    expect(formatAxis("cpu", 0.3)).toBe("0.30");
    expect(formatAxis("memory", 0)).toBe("0");
    expect(formatAxis("memory", 128.4)).toBe("128");
    expect(formatAxis("gpu", 0)).toBe("0%");
    expect(formatAxis("gpu", 2)).toBe("2%");
    expect(formatAxis("gpu", 2.5)).toBe("2.5%");

    expect(formatRange("cpu", 0.6)).toBe("0–0.60 core");
    expect(formatRange("memory", 512)).toBe("0–512 MB");
    expect(formatRange("gpu", 2)).toBe("0–2%");
    expect(formatRange("gpu", 2.5)).toBe("0–2.5%");
  });
});

describe("relative time", () => {
  const now = new Date(2027, 0, 10, 12, 0, 0).getTime();

  it("shows just now under one minute", () => {
    expect(formatRelative(now, t, now)).toBe("刚刚");
    expect(formatRelative(now - 59_999, t, now)).toBe("刚刚");
    expect(formatRelative(now + 5_000, t, now)).toBe("刚刚");
  });

  it("shows minutes and hours", () => {
    expect(formatRelative(now - 60_000, t, now)).toBe("1 分钟前");
    expect(formatRelative(now - 59 * 60_000, t, now)).toBe("59 分钟前");
    expect(formatRelative(now - 3_600_000, t, now)).toBe("1 小时前");
    expect(formatRelative(now - 11 * 3_600_000, t, now)).toBe("11 小时前");
  });

  it("uses calendar day for yesterday and days", () => {
    const yesterday = new Date(2027, 0, 9, 10, 0, 0).getTime();
    expect(formatRelative(yesterday, t, now)).toBe("昨天");
    const twoDays = new Date(2027, 0, 8, 12, 0, 0).getTime();
    expect(formatRelative(twoDays, t, now)).toBe("2 天前");
    const sixDays = new Date(2027, 0, 4, 12, 0, 0).getTime();
    expect(formatRelative(sixDays, t, now)).toBe("6 天前");
  });

  it("keeps sub-24h cross-day samples in hours", () => {
    const early = new Date(2027, 0, 10, 1, 0, 0).getTime();
    const late = new Date(2027, 0, 9, 23, 0, 0).getTime();
    expect(formatRelative(late, t, early)).toBe("2 小时前");
  });

  it("falls back to an absolute date after a week", () => {
    const old = new Date(2027, 0, 1, 12, 0, 0).getTime();
    expect(formatRelative(old, t, now)).toBe("2027-01-01");
    expect(formatDate(old)).toBe("2027-01-01");
  });

  it("switches to the English dictionary", () => {
    prefs.lang = "en";
    expect(formatRelative(now - 30_000, t, now)).toBe("just now");
    expect(formatRelative(now - 5 * 60_000, t, now)).toBe("5 min ago");
    expect(formatRelative(now - 3 * 3_600_000, t, now)).toBe("3 h ago");
    const yesterday = new Date(2027, 0, 9, 10, 0, 0).getTime();
    expect(formatRelative(yesterday, t, now)).toBe("yesterday");
    const twoDays = new Date(2027, 0, 8, 12, 0, 0).getTime();
    expect(formatRelative(twoDays, t, now)).toBe("2 d ago");
  });
});
