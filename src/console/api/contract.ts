export const COMMANDS = {
  snapshot: "console_snapshot",
  logsTail: "console_logs_tail",
  setPaused: "console_set_paused",
  setScreenSet: "console_set_screen_set",
  removeBinding: "console_remove_binding",
  retargetBinding: "console_retarget_binding",
  rescanSets: "console_rescan_sets",
  importSet: "console_import_set",
  deleteSet: "console_delete_set",
  openFolder: "console_open_folder",
  clearLogs: "console_clear_logs",
  setAutostart: "console_set_autostart",
} as const;

export const EVENTS = {
  state: "console:state",
  resources: "console:resources",
  log: "console:log",
} as const;

export const ERROR_CODES = [
  "config_invalid",
  "screen_not_found",
  "screen_identity_missing",
  "binding_out_of_range",
  "binding_exists",
  "set_exists",
  "set_not_folder",
  "set_no_entry",
  "set_name_invalid",
  "set_copy_failed",
  "set_delete_failed",
  "config_save_failed",
  "open_failed",
  "autostart_failed",
  "unknown",
] as const;

export type ConsoleErrorCode = (typeof ERROR_CODES)[number];

export type Level = "ERROR" | "WARN" | "INFO" | "DEBUG";

export interface ConsoleSnapshot {
  revision: number;
  version: string;
  paused: boolean;
  autostart: boolean;
  config: {
    path: string;
    state: "ok" | "invalid" | "unavailable";
    error: string | null;
  };
  serviceRoot: string;
  log: { path: string; level: "error" | "warn" | "info" | "debug" };
  monitors: MonitorState[];
  offline: BindingState[];
  library: LibrarySet[];
  resources: ResourceSample[];
}

export interface MonitorState {
  name: string;
  id: string | null;
  number: number;
  primary: boolean;
  friendly: string;
  width: number;
  height: number;
  scale: number;
  bindingIndex: number | null;
  target: string | null;
  pin: "primary" | "device" | "shared" | null;
  set: string | null;
  affectedScreens: number;
  canvas: {
    label: string;
    state: "starting" | "running" | "entry_failed";
    error: string | null;
  } | null;
}

export interface BindingState {
  index: number;
  target: string;
  set: string;
  entry: "ready" | "failed";
  reason: string | null;
}

export interface LibrarySet {
  name: string;
  entry: string;
  updatedAt: number;
  state: "in_use" | "pending" | "unused";
}

export interface ResourceSample {
  at: number;
  cpu: number;
  memMb: number;
  gpu: number | null;
}

export interface LogEntry {
  seq: number;
  time: string;
  level: Level;
  module: string;
  text: string;
}

export interface ConsoleError {
  code: ConsoleErrorCode;
  detail: string | null;
}

export interface ImportFailure {
  path: string;
  code: ConsoleErrorCode;
  detail: string | null;
}

export interface ImportResult {
  imported: string[];
  failed: ImportFailure[];
  snapshot: ConsoleSnapshot;
}

export type OpenFolderTarget = "config" | "log" | "set";

export type DragDropEvent =
  | { type: "enter"; paths: string[] }
  | { type: "over" }
  | { type: "drop"; paths: string[] }
  | { type: "leave" };

export type Unlisten = () => void;

export interface WindowApi {
  minimize(): Promise<void>;
  toggleMaximize(): Promise<void>;
  close(): Promise<void>;
  isMaximized(): Promise<boolean>;
  onResized(handler: () => void): Promise<Unlisten>;
}

export interface ConsoleApi {
  snapshot(): Promise<ConsoleSnapshot>;
  logsTail(limit: number): Promise<LogEntry[]>;
  setPaused(paused: boolean): Promise<ConsoleSnapshot>;
  setScreenSet(monitor: string, set: string): Promise<ConsoleSnapshot>;
  removeBinding(index: number): Promise<ConsoleSnapshot>;
  retargetBinding(index: number, monitor: string): Promise<ConsoleSnapshot>;
  rescanSets(): Promise<ConsoleSnapshot>;
  importSet(paths: string[]): Promise<ImportResult>;
  deleteSet(name: string): Promise<ConsoleSnapshot>;
  openFolder(target: OpenFolderTarget, name?: string): Promise<void>;
  clearLogs(): Promise<void>;
  setAutostart(enabled: boolean): Promise<ConsoleSnapshot>;
  onState(handler: (snapshot: ConsoleSnapshot) => void): Promise<Unlisten>;
  onResources(handler: (sample: ResourceSample) => void): Promise<Unlisten>;
  onLog(handler: (entry: LogEntry) => void): Promise<Unlisten>;
  onDragDrop(handler: (event: DragDropEvent) => void): Promise<Unlisten>;
  window: WindowApi;
}
