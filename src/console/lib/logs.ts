import type { Level, LogEntry } from "../api/contract";

export type LogLevelFilter = "all" | "info" | "warn" | "error";

export interface LogFilter {
  level: LogLevelFilter;
  module: string;
  query: string;
}

const LEVEL_BY_FILTER: Record<Exclude<LogLevelFilter, "all">, Level> = {
  info: "INFO",
  warn: "WARN",
  error: "ERROR",
};

export function logRowText(entry: LogEntry): string {
  return `${entry.time} ${entry.level} [${entry.module}] ${entry.text}`;
}

export function filterLogs(entries: readonly LogEntry[], filter: LogFilter): LogEntry[] {
  const query = filter.query.trim().toLowerCase();
  return entries.filter((entry) => {
    if (filter.level !== "all" && entry.level !== LEVEL_BY_FILTER[filter.level]) return false;
    if (filter.module && entry.module !== filter.module) return false;
    if (query && !logRowText(entry).toLowerCase().includes(query)) return false;
    return true;
  });
}

export function mergeLogs(
  existing: readonly LogEntry[],
  incoming: readonly LogEntry[],
  limit = 500,
): LogEntry[] {
  const bySeq = new Map<number, LogEntry>();
  for (const entry of existing) bySeq.set(entry.seq, entry);
  for (const entry of incoming) bySeq.set(entry.seq, entry);
  const merged = Array.from(bySeq.values()).sort((a, b) => a.seq - b.seq);
  return merged.length > limit ? merged.slice(merged.length - limit) : merged;
}

export function collectModules(entries: readonly LogEntry[]): string[] {
  return Array.from(new Set(entries.map((entry) => entry.module))).sort();
}

export function copyLogText(entries: readonly LogEntry[]): string {
  return entries.map(logRowText).join("\n");
}

export function keepLogsAfterSeq(entries: readonly LogEntry[], cutoff: number): LogEntry[] {
  return entries.filter((entry) => entry.seq > cutoff);
}
