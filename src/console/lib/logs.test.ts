import { describe, expect, it } from "vitest";
import type { LogEntry } from "../api/contract";
import { collectModules, copyLogText, filterLogs, keepLogsAfterSeq, mergeLogs, type LogFilter } from "./logs";

function entry(seq: number, level: LogEntry["level"], module: string, text: string): LogEntry {
  return { seq, time: `10:00:0${seq % 10}.000`, level, module, text };
}

const entries: LogEntry[] = [
  entry(1, "INFO", "app", "app.start version=0.1.0"),
  entry(2, "WARN", "config", "config.reload_rejected reason=bad"),
  entry(3, "ERROR", "canvas", "entry.failed reason=Missing"),
  entry(4, "DEBUG", "desktop.hit", "hit.state transparent=true"),
  entry(5, "INFO", "bridge", "topic.subscribe topic=time"),
];

const base: LogFilter = { level: "all", module: "", query: "" };

describe("filterLogs", () => {
  it("returns everything for the all filter", () => {
    expect(filterLogs(entries, base).map((item) => item.seq)).toEqual([1, 2, 3, 4, 5]);
  });

  it("matches levels exactly and hides DEBUG outside the all filter", () => {
    expect(filterLogs(entries, { ...base, level: "info" }).map((item) => item.seq)).toEqual([1, 5]);
    expect(filterLogs(entries, { ...base, level: "warn" }).map((item) => item.seq)).toEqual([2]);
    expect(filterLogs(entries, { ...base, level: "error" }).map((item) => item.seq)).toEqual([3]);
  });

  it("filters by module", () => {
    expect(filterLogs(entries, { ...base, module: "config" }).map((item) => item.seq)).toEqual([2]);
    expect(filterLogs(entries, { ...base, module: "missing" })).toEqual([]);
  });

  it("matches the whole row text case-insensitively", () => {
    expect(filterLogs(entries, { ...base, query: "REASON=bad" }).map((item) => item.seq)).toEqual([2]);
    expect(filterLogs(entries, { ...base, query: "[desktop.hit]" }).map((item) => item.seq)).toEqual([4]);
    expect(filterLogs(entries, { ...base, query: "10:00:05" }).map((item) => item.seq)).toEqual([5]);
    expect(filterLogs(entries, { ...base, query: "nothing" })).toEqual([]);
  });

  it("combines level, module and query filters", () => {
    expect(
      filterLogs(entries, { level: "info", module: "bridge", query: "topic" }).map((item) => item.seq),
    ).toEqual([5]);
    expect(filterLogs(entries, { level: "warn", module: "app", query: "" })).toEqual([]);
  });
});

describe("mergeLogs", () => {
  it("dedupes by seq and keeps ascending order", () => {
    const merged = mergeLogs([entries[2], entries[0]], [entries[1], entries[2]]);
    expect(merged.map((item) => item.seq)).toEqual([1, 2, 3]);
  });

  it("keeps the incoming entry for a duplicated seq", () => {
    const replacement = { ...entries[0], text: "replaced" };
    const merged = mergeLogs([entries[0]], [replacement]);
    expect(merged).toHaveLength(1);
    expect(merged[0].text).toBe("replaced");
  });

  it("keeps only the newest 500 entries", () => {
    const many = Array.from({ length: 520 }, (_, index) => entry(index + 1, "INFO", "app", `n=${index}`));
    const merged = mergeLogs([], many, 500);
    expect(merged).toHaveLength(500);
    expect(merged[0].seq).toBe(21);
    expect(merged[499].seq).toBe(520);
  });
});

describe("log helpers", () => {
  it("collects sorted unique module names", () => {
    expect(collectModules(entries)).toEqual(["app", "bridge", "canvas", "config", "desktop.hit"]);
    expect(collectModules([])).toEqual([]);
  });

  it("builds copy text from visible rows", () => {
    expect(copyLogText(filterLogs(entries, { ...base, level: "warn" }))).toBe(
      "10:00:02.000 WARN [config] config.reload_rejected reason=bad",
    );
    expect(copyLogText([])).toBe("");
  });

  it("keeps only logs newer than the clear cutoff", () => {
    expect(keepLogsAfterSeq([], 0)).toEqual([]);
    expect(keepLogsAfterSeq(entries, 2).map((item) => item.seq)).toEqual([3, 4, 5]);
    expect(keepLogsAfterSeq(entries, 5)).toEqual([]);
    expect(keepLogsAfterSeq([...entries, entry(6, "INFO", "app", "late")], 5).map((item) => item.seq)).toEqual([6]);
  });
});
