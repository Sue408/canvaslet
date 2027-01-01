import type { Translate } from "../i18n";

export type MetricKind = "cpu" | "memory" | "gpu";

const DASH = "—";

export function formatCpu(value: number | null | undefined): string {
  return typeof value === "number" && Number.isFinite(value) ? value.toFixed(2) : DASH;
}

export function formatMemMb(value: number | null | undefined): string {
  return typeof value === "number" && Number.isFinite(value) ? String(Math.round(value)) : DASH;
}

export function formatGpu(value: number | null | undefined): string {
  return typeof value === "number" && Number.isFinite(value) ? value.toFixed(1) : DASH;
}

function formatGpuAxis(value: number): string {
  return Number.isInteger(value) ? String(value) : value.toFixed(1);
}

export function formatAxis(kind: MetricKind, value: number): string {
  if (kind === "cpu") return value === 0 ? "0" : value.toFixed(2);
  if (kind === "memory") return value === 0 ? "0" : String(Math.round(value));
  return `${formatGpuAxis(value)}%`;
}

export function formatRange(kind: MetricKind, range: number): string {
  if (kind === "cpu") return `0–${range.toFixed(2)} core`;
  if (kind === "memory") return `0–${Math.round(range)} MB`;
  return `0–${formatGpuAxis(range)}%`;
}

export function formatDate(at: number): string {
  const date = new Date(at);
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

function startOfDay(at: number): number {
  const date = new Date(at);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

export function formatRelative(at: number, translate: Translate, now = Date.now()): string {
  const diff = Math.max(0, now - at);
  if (diff < 60_000) return translate("time.justNow");
  if (diff < 3_600_000) return translate("time.minutesAgo", { n: Math.floor(diff / 60_000) });
  if (diff < 86_400_000) return translate("time.hoursAgo", { n: Math.floor(diff / 3_600_000) });
  const dayDiff = Math.round((startOfDay(now) - startOfDay(at)) / 86_400_000);
  if (dayDiff === 1) return translate("time.yesterday");
  if (dayDiff >= 2 && dayDiff < 7) return translate("time.daysAgo", { n: dayDiff });
  return formatDate(at);
}
