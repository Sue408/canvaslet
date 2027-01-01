import type {
  BindingState,
  ConsoleApi,
  ConsoleSnapshot,
  DragDropEvent,
  ImportFailure,
  LibrarySet,
  LogEntry,
  MonitorState,
  ResourceSample,
  Unlisten,
} from "./contract";
import {
  baseName,
  clone,
  entryOf,
  error,
  isValidSetName,
  logTime,
  LOG_TEMPLATES,
  matchesTarget,
  MONITORS,
  pinOf,
  sleep,
  type MockBinding,
  type MockMonitor,
  type MockSet,
} from "./mock-helpers";

export const MOCK_RESOURCE_INTERVAL_MS = 1000 / 30;
export const MOCK_RESOURCE_LIMIT = 1800;

export function createMockApi(): ConsoleApi {
  const params = new URLSearchParams(window.location.search);
  const scenario = params.get("scenario");
  const isError = scenario === "error";
  const now = Date.now();
  const screens: MockMonitor[] = MONITORS.map((monitor) =>
    scenario === "no-identity" && !monitor.primary ? { ...monitor, id: null } : monitor,
  );

  let revision = 1;
  let paused = params.get("paused") === "1";
  let autostart = false;

  const sets: MockSet[] =
    scenario === "empty"
      ? []
      : [
          { name: "epoch", entry: entryOf("epoch"), updatedAt: now - 2 * 3_600_000 },
          ...(isError
            ? []
            : [{ name: "storm", entry: entryOf("storm"), updatedAt: now - 26 * 3_600_000 }]),
          { name: "minimal", entry: entryOf("minimal"), updatedAt: now - 3 * 24 * 3_600_000 },
          { name: "graph", entry: entryOf("graph"), updatedAt: now - 5 * 24 * 3_600_000 },
        ];

  let bindings: MockBinding[] =
    scenario === "empty"
      ? []
      : isError
        ? [
            { target: "*", set: entryOf("storm") },
            { target: "id:DELL-U2415-8J0X123", set: entryOf("graph") },
          ]
        : scenario === "no-identity"
          ? [
              { target: "primary", set: entryOf("epoch") },
              { target: "secondary", set: entryOf("storm") },
              { target: "id:DELL-U2415-8J0X123", set: entryOf("graph") },
            ]
          : [
              { target: "primary", set: entryOf("epoch") },
              { target: "id:BOE-0A1F-EDID-002", set: entryOf("storm") },
              { target: "id:DELL-U2415-8J0X123", set: entryOf("graph") },
            ];

  const stateHandlers = new Set<(snapshot: ConsoleSnapshot) => void>();
  const resourceHandlers = new Set<(sample: ResourceSample) => void>();
  const logHandlers = new Set<(entry: LogEntry) => void>();
  const dragHandlers = new Set<(event: DragDropEvent) => void>();
  const resizedHandlers = new Set<() => void>();
  let maximized = false;

  let seq = 0;
  let logs: LogEntry[] = [];

  for (let index = 0; index < 18; index += 1) {
    seq += 1;
    logs.push({
      seq,
      time: logTime(now - (18 - index) * 700),
      ...LOG_TEMPLATES[index % LOG_TEMPLATES.length],
    });
  }

  let tick = 0;

  function makeSample(at: number, index: number, live: boolean): ResourceSample {
    const spike = live && tick % 17 === 13;
    const phase = index;
    const cpu = spike
      ? 0.46 + 0.05 * Math.sin(phase)
      : 0.1 + 0.05 * Math.sin(phase / 6) + 0.025 * Math.sin(phase / 2.3);
    const memMb = spike
      ? 360
      : Math.round(168 + 12 * Math.sin(phase / 8) + 5 * Math.cos(phase / 3) + index * 0.05);
    const gpu = isError
      ? null
      : spike
        ? 3.4 + 0.3 * Math.cos(phase)
        : index % 13 === 7
          ? null
          : 0.7 + 0.4 * Math.sin(phase / 5) + 0.25 * Math.cos(phase / 2.1);
    return { at, cpu: Math.max(0, cpu), memMb: Math.max(0, memMb), gpu };
  }

  let resources: ResourceSample[] = [];
  for (let index = 0; index < MOCK_RESOURCE_LIMIT; index += 1) {
    resources.push(
      makeSample(now - (MOCK_RESOURCE_LIMIT - 1 - index) * MOCK_RESOURCE_INTERVAL_MS, index, false),
    );
  }

  function setExists(entry: string): boolean {
    return sets.some((item) => item.entry === entry);
  }

  function derive(): { monitors: MonitorState[]; offline: BindingState[]; library: LibrarySet[] } {
    const hits = screens.map((monitor) =>
      bindings.findIndex((binding) => matchesTarget(binding.target, monitor)),
    );
    const claimedIndexes = new Set(hits.filter((index) => index >= 0));
    const counts = new Map<number, number>();
    for (const index of hits) {
      if (index >= 0) counts.set(index, (counts.get(index) ?? 0) + 1);
    }
    const onlineEntries = new Set<string>();
    const offlineEntries = new Set<string>();
    const offline: BindingState[] = [];
    bindings.forEach((binding, index) => {
      if (claimedIndexes.has(index)) {
        onlineEntries.add(binding.set);
        return;
      }
      const ready = setExists(binding.set);
      offlineEntries.add(binding.set);
      offline.push({
        index,
        target: binding.target,
        set: binding.set,
        entry: ready ? "ready" : "failed",
        reason: ready ? null : "entry not found",
      });
    });
    const monitors: MonitorState[] = screens.map((monitor, position) => {
      const index = hits[position];
      if (index < 0) {
        return {
          name: monitor.name,
          id: monitor.id,
          number: monitor.number,
          primary: monitor.primary,
          friendly: monitor.friendly,
          width: monitor.width,
          height: monitor.height,
          scale: monitor.scale,
          bindingIndex: null,
          target: null,
          pin: null,
          set: null,
          affectedScreens: 0,
          canvas: null,
        };
      }
      const binding = bindings[index];
      const ready = setExists(binding.set);
      return {
        name: monitor.name,
        id: monitor.id,
        number: monitor.number,
        primary: monitor.primary,
        friendly: monitor.friendly,
        width: monitor.width,
        height: monitor.height,
        scale: monitor.scale,
        bindingIndex: index,
        target: binding.target,
        pin: pinOf(binding.target),
        set: binding.set,
        affectedScreens: counts.get(index) ?? 0,
        canvas: {
          label: `canvas-${index}-DISPLAY${monitor.number}`,
          state: ready ? "running" : "entry_failed",
          error: ready ? null : "entry not found",
        },
      };
    });
    const library: LibrarySet[] = sets
      .map((item) => ({
        name: item.name,
        entry: item.entry,
        updatedAt: item.updatedAt,
        state: onlineEntries.has(item.entry)
          ? ("in_use" as const)
          : offlineEntries.has(item.entry)
            ? ("pending" as const)
            : ("unused" as const),
      }))
      .sort((a, b) => a.name.localeCompare(b.name));
    return { monitors, offline, library };
  }

  function currentSnapshot(): ConsoleSnapshot {
    const derived = derive();
    return {
      revision,
      version: "0.1.0",
      paused,
      autostart,
      config: {
        path: "C:\\Users\\apnea\\AppData\\Roaming\\Canvaslet\\canvaslet.toml",
        state: isError ? "invalid" : "ok",
        error: isError ? "TOML parse error at line 2, column 17: invalid table header" : null,
      },
      serviceRoot: "D:\\Apps\\Utility\\Canvaslet",
      log: { path: "logs\\canvaslet.log", level: "info" },
      monitors: derived.monitors,
      offline: derived.offline,
      library: derived.library,
      resources: clone(resources),
    };
  }

  function emitState(): void {
    revision += 1;
    const snapshot = clone(currentSnapshot());
    stateHandlers.forEach((handler) => handler(clone(snapshot)));
  }

  function emitResource(sample: ResourceSample): void {
    resourceHandlers.forEach((handler) => handler(clone(sample)));
  }

  function emitLog(entry: LogEntry): void {
    logHandlers.forEach((handler) => handler(clone(entry)));
  }

  function emitDrag(event: DragDropEvent): void {
    dragHandlers.forEach((handler) => handler(event));
  }

  window.setInterval(() => {
    tick += 1;
    const sample = makeSample(Date.now(), MOCK_RESOURCE_LIMIT - 1 + tick, true);
    resources = [...resources, sample].slice(-MOCK_RESOURCE_LIMIT);
    emitResource(sample);
  }, MOCK_RESOURCE_INTERVAL_MS);

  window.setInterval(() => {
    seq += 1;
    const entry: LogEntry = {
      seq,
      time: logTime(Date.now()),
      ...LOG_TEMPLATES[tick % LOG_TEMPLATES.length],
    };
    logs = [...logs, entry].slice(-500);
    emitLog(entry);
  }, 1400);

  let dragDepth = 0;
  const hasFiles = (event: DragEvent) =>
    Array.from(event.dataTransfer?.types ?? []).includes("Files");

  function dragPaths(dataTransfer: DataTransfer | null): string[] {
    if (!dataTransfer) return [];
    const paths: string[] = [];
    for (const item of Array.from(dataTransfer.items)) {
      if (item.kind !== "file") continue;
      const entry = (item as DataTransferItem & { webkitGetAsEntry?: () => FileSystemEntry | null })
        .webkitGetAsEntry?.();
      const name = entry?.name ?? item.getAsFile()?.name;
      if (name) paths.push(`D:\\mock\\${name}`);
    }
    if (paths.length > 0) return paths;
    return Array.from(dataTransfer.files).map((file) => `D:\\mock\\${file.name}`);
  }

  window.addEventListener("dragenter", (event) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    dragDepth += 1;
    emitDrag({ type: "enter", paths: dragPaths(event.dataTransfer) });
  });
  window.addEventListener("dragover", (event) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    emitDrag({ type: "over" });
  });
  window.addEventListener("dragleave", (event) => {
    if (!hasFiles(event)) return;
    dragDepth = Math.max(0, dragDepth - 1);
    if (dragDepth === 0) emitDrag({ type: "leave" });
  });
  window.addEventListener("drop", (event) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    dragDepth = 0;
    emitDrag({ type: "drop", paths: dragPaths(event.dataTransfer) });
  });

  function upsertBinding(target: string, set: string): void {
    const existing = bindings.findIndex((binding) => binding.target === target);
    if (existing >= 0) {
      bindings[existing] = { ...bindings[existing], set };
      return;
    }
    let insertAt = 0;
    while (insertAt < bindings.length && bindings[insertAt].target === "primary") insertAt += 1;
    bindings = [...bindings.slice(0, insertAt), { target, set }, ...bindings.slice(insertAt)];
  }

  function subscribe<T>(handlers: Set<T>, handler: T): Promise<Unlisten> {
    handlers.add(handler);
    return Promise.resolve(() => {
      handlers.delete(handler);
    });
  }

  return {
    async snapshot() {
      await sleep();
      return clone(currentSnapshot());
    },
    async logsTail(limit) {
      await sleep();
      const count = Math.min(500, Math.max(0, limit));
      return clone(logs.slice(Math.max(0, logs.length - count)));
    },
    async setPaused(value) {
      await sleep();
      paused = value;
      emitState();
      return clone(currentSnapshot());
    },
    async setScreenSet(monitorName, set) {
      await sleep();
      if (isError) throw error("config_invalid", "canvaslet.toml is not valid TOML");
      const monitor = screens.find((item) => item.name === monitorName);
      if (!monitor) throw error("screen_not_found", monitorName);
      if (!setExists(set)) throw error("set_no_entry", set);
      const hit = bindings.findIndex((binding) => matchesTarget(binding.target, monitor));
      const exclusive =
        hit >= 0 &&
        (bindings[hit].target === "primary" || bindings[hit].target.startsWith("id:"));
      if (exclusive) {
        bindings[hit] = { ...bindings[hit], set };
      } else if (monitor.primary) {
        upsertBinding("primary", set);
      } else {
        if (!monitor.id) throw error("screen_identity_missing", monitorName);
        upsertBinding(`id:${monitor.id}`, set);
      }
      emitState();
      return clone(currentSnapshot());
    },
    async removeBinding(index) {
      await sleep();
      if (isError) throw error("config_invalid", "canvaslet.toml is not valid TOML");
      if (!Number.isInteger(index) || index < 0 || index >= bindings.length) {
        throw error("binding_out_of_range", String(index));
      }
      bindings = bindings.filter((_, position) => position !== index);
      emitState();
      return clone(currentSnapshot());
    },
    async retargetBinding(index, monitorName) {
      await sleep();
      if (isError) throw error("config_invalid", "canvaslet.toml is not valid TOML");
      if (!Number.isInteger(index) || index < 0 || index >= bindings.length) {
        throw error("binding_out_of_range", String(index));
      }
      const monitor = screens.find((item) => item.name === monitorName);
      if (!monitor) throw error("screen_not_found", monitorName);
      if (!monitor.id) throw error("screen_identity_missing", monitorName);
      const target = `id:${monitor.id}`;
      if (bindings.some((binding, position) => position !== index && binding.target === target)) {
        throw error("binding_exists", target);
      }
      bindings = bindings.map((binding, position) =>
        position === index ? { ...binding, target } : binding,
      );
      emitState();
      return clone(currentSnapshot());
    },
    async rescanSets() {
      await sleep();
      return clone(currentSnapshot());
    },
    async importSet(paths) {
      await sleep();
      const imported: string[] = [];
      const failed: ImportFailure[] = [];
      for (const path of paths) {
        const normalized = path.replace(/\\/g, "/").replace(/\/+$/, "");
        if (normalized.toLowerCase().endsWith(".html")) {
          failed.push({ path, code: "set_not_folder", detail: path });
          continue;
        }
        const name = baseName(path);
        if (!isValidSetName(name)) {
          failed.push({ path, code: "set_name_invalid", detail: name });
          continue;
        }
        if (sets.some((item) => item.name === name) || imported.includes(name)) {
          failed.push({ path, code: "set_exists", detail: name });
          continue;
        }
        if (isError && name === "broken") {
          failed.push({ path, code: "set_no_entry", detail: entryOf(name) });
          continue;
        }
        sets.push({ name, entry: entryOf(name), updatedAt: Date.now() });
        imported.push(name);
      }
      if (imported.length > 0) emitState();
      return { imported, failed, snapshot: clone(currentSnapshot()) };
    },
    async deleteSet(name) {
      await sleep();
      const index = sets.findIndex((item) => item.name === name);
      if (index < 0) throw error("set_delete_failed", name);
      sets.splice(index, 1);
      emitState();
      return clone(currentSnapshot());
    },
    async openFolder(target, name) {
      await sleep();
      if (target === "set") {
        if (!name || !sets.some((item) => item.name === name)) {
          throw error("open_failed", `set not found: ${name ?? ""}`);
        }
      }
    },
    async clearLogs() {
      await sleep();
      logs = [];
    },
    async setAutostart(enabled) {
      await sleep();
      if (isError) throw error("autostart_failed", "mock failure");
      autostart = enabled;
      emitState();
      return clone(currentSnapshot());
    },
    onState: (handler) => subscribe(stateHandlers, handler),
    onResources: (handler) => subscribe(resourceHandlers, handler),
    onLog: (handler) => subscribe(logHandlers, handler),
    onDragDrop: (handler) => subscribe(dragHandlers, handler),
    window: {
      minimize: () => sleep(60),
      async toggleMaximize() {
        await sleep(60);
        maximized = !maximized;
        resizedHandlers.forEach((handler) => handler());
      },
      close: () => sleep(60),
      isMaximized: async () => maximized,
      onResized: (handler) => subscribe(resizedHandlers, handler),
    },
  };
}
