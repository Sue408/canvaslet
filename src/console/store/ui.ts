import { reactive } from "vue";
import type { BindingState, LibrarySet, MonitorState } from "../api/contract";
import { t } from "../i18n";
import { errorText, normalizeError } from "../lib/errors";
import type { LogLevelFilter } from "../lib/logs";

export type Page = "desktop" | "performance" | "components" | "logs" | "settings";
export type ToastKind = "success" | "warning" | "error";

export interface Toast {
  id: number;
  kind: ToastKind;
  text: string;
}

export type DialogState =
  | { kind: "set-picker"; monitor: MonitorState }
  | { kind: "screen-picker"; binding: BindingState }
  | { kind: "confirm-unmount"; monitor: MonitorState }
  | { kind: "confirm-remove-binding"; binding: BindingState }
  | { kind: "confirm-delete-set"; set: LibrarySet };

interface UiState {
  page: Page;
  logLevel: LogLevelFilter;
  logModule: string;
  logQuery: string;
  setQuery: string;
  dialog: DialogState | null;
  toasts: Toast[];
  dragging: boolean;
  logFollow: boolean;
}

function isPage(value: string | null): value is Page {
  return (
    value === "desktop" ||
    value === "performance" ||
    value === "components" ||
    value === "logs" ||
    value === "settings"
  );
}

function initialPage(): Page {
  if (import.meta.env.DEV) {
    const view = new URLSearchParams(window.location.search).get("view");
    if (isPage(view)) return view;
  }
  return "desktop";
}

export const ui = reactive<UiState>({
  page: initialPage(),
  logLevel: "all",
  logModule: "",
  logQuery: "",
  setQuery: "",
  dialog: null,
  toasts: [],
  dragging: false,
  logFollow: true,
});

let nextToastId = 1;
const toastTimers = new Map<number, number>();

export function dismissToast(id: number): void {
  const index = ui.toasts.findIndex((item) => item.id === id);
  if (index >= 0) ui.toasts.splice(index, 1);
  const timer = toastTimers.get(id);
  if (timer !== undefined) {
    window.clearTimeout(timer);
    toastTimers.delete(id);
  }
}

export function toast(kind: ToastKind, text: string): void {
  const id = nextToastId;
  nextToastId += 1;
  ui.toasts.push({ id, kind, text });
  const duration = kind === "success" ? 3000 : kind === "warning" ? 5000 : 6000;
  const timer = window.setTimeout(() => dismissToast(id), duration);
  toastTimers.set(id, timer);
}

export function toastError(error: unknown): void {
  const normalized = normalizeError(error);
  toast("error", errorText(normalized, t));
}

export function openDialog(dialog: DialogState): void {
  ui.dialog = dialog;
}

export function closeDialog(): void {
  ui.dialog = null;
}
