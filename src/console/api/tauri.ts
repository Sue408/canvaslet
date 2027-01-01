import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  COMMANDS,
  EVENTS,
  type ConsoleApi,
  type ConsoleSnapshot,
  type DragDropEvent,
  type ImportResult,
  type LogEntry,
  type Unlisten,
} from "./contract";

function subscribe<T>(event: string, handler: (payload: T) => void): Promise<Unlisten> {
  return listen<T>(event, (message) => handler(message.payload)).then((unlisten) => () => {
    unlisten();
  });
}

export const tauriApi: ConsoleApi = {
  snapshot: () => invoke<ConsoleSnapshot>(COMMANDS.snapshot),
  logsTail: (limit) => invoke<LogEntry[]>(COMMANDS.logsTail, { limit }),
  setPaused: (paused) => invoke<ConsoleSnapshot>(COMMANDS.setPaused, { paused }),
  setScreenSet: (monitor, set) => invoke<ConsoleSnapshot>(COMMANDS.setScreenSet, { monitor, set }),
  removeBinding: (index) => invoke<ConsoleSnapshot>(COMMANDS.removeBinding, { index }),
  retargetBinding: (index, monitor) =>
    invoke<ConsoleSnapshot>(COMMANDS.retargetBinding, { index, monitor }),
  rescanSets: () => invoke<ConsoleSnapshot>(COMMANDS.rescanSets),
  importSet: (paths) => invoke<ImportResult>(COMMANDS.importSet, { paths }),
  deleteSet: (name) => invoke<ConsoleSnapshot>(COMMANDS.deleteSet, { name }),
  openFolder: (target, name) => invoke<void>(COMMANDS.openFolder, { target, name: name ?? null }),
  clearLogs: () => invoke<void>(COMMANDS.clearLogs),
  setAutostart: (enabled) => invoke<ConsoleSnapshot>(COMMANDS.setAutostart, { enabled }),
  onState: (handler) => subscribe(EVENTS.state, handler),
  onResources: (handler) => subscribe(EVENTS.resources, handler),
  onLog: (handler) => subscribe(EVENTS.log, handler),
  onDragDrop: (handler) =>
    getCurrentWindow()
      .onDragDropEvent((event) => {
        const payload = event.payload;
        let mapped: DragDropEvent;
        if (payload.type === "enter") mapped = { type: "enter", paths: payload.paths };
        else if (payload.type === "over") mapped = { type: "over" };
        else if (payload.type === "drop") mapped = { type: "drop", paths: payload.paths };
        else mapped = { type: "leave" };
        handler(mapped);
      })
      .then((unlisten) => () => {
        unlisten();
      }),
  window: {
    minimize: () => getCurrentWindow().minimize(),
    toggleMaximize: () => getCurrentWindow().toggleMaximize(),
    close: () => getCurrentWindow().close(),
    isMaximized: () => getCurrentWindow().isMaximized(),
    onResized: (handler) =>
      getCurrentWindow()
        .onResized(() => handler())
        .then((unlisten) => () => {
          unlisten();
        }),
  },
};
