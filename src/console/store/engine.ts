import { ref, shallowRef } from "vue";
import { getApi } from "../api";
import type {
  ConsoleApi,
  ConsoleSnapshot,
  DragDropEvent,
  ImportResult,
  LogEntry,
  OpenFolderTarget,
  ResourceSample,
  Unlisten,
} from "../api/contract";
import { keepLogsAfterSeq, mergeLogs } from "../lib/logs";

const RESOURCE_LIMIT = 1800;
const LOG_LIMIT = 500;

export const snapshot = shallowRef<ConsoleSnapshot | null>(null);
export const logs = ref<LogEntry[]>([]);
export const resources = shallowRef<ResourceSample[]>([]);

let api: ConsoleApi | null = null;
let started: Promise<void> | null = null;

async function resolveApi(): Promise<ConsoleApi> {
  if (!api) api = await getApi();
  return api;
}

function mergeSamples(
  current: readonly ResourceSample[],
  incoming: readonly ResourceSample[],
): ResourceSample[] {
  if (incoming.length === 1) {
    const sample = incoming[0];
    const last = current.length > 0 ? current[current.length - 1] : null;
    if (!last || sample.at > last.at) {
      const start = current.length >= RESOURCE_LIMIT ? current.length - RESOURCE_LIMIT + 1 : 0;
      const merged = current.slice(start);
      merged.push(sample);
      return merged;
    }
    if (last.at === sample.at) {
      const merged = current.slice();
      merged[merged.length - 1] = sample;
      return merged;
    }
  }
  const byAt = new Map<number, ResourceSample>();
  for (const sample of current) byAt.set(sample.at, sample);
  for (const sample of incoming) byAt.set(sample.at, sample);
  const merged = Array.from(byAt.values()).sort((a, b) => a.at - b.at);
  return merged.length > RESOURCE_LIMIT ? merged.slice(merged.length - RESOURCE_LIMIT) : merged;
}

export function applySnapshot(next: ConsoleSnapshot): void {
  if (snapshot.value && next.revision < snapshot.value.revision) return;
  snapshot.value = next;
  resources.value = mergeSamples(resources.value, next.resources);
}

function applyResource(sample: ResourceSample): void {
  resources.value = mergeSamples(resources.value, [sample]);
}

export function startEngine(): Promise<void> {
  if (!started) {
    started = (async () => {
      const resolved = await resolveApi();
      await Promise.all([
        resolved.onState(applySnapshot),
        resolved.onResources(applyResource),
        resolved.onLog((entry) => {
          logs.value = mergeLogs(logs.value, [entry], LOG_LIMIT);
        }),
      ]);
      const [initialSnapshot, initialLogs] = await Promise.all([
        resolved.snapshot(),
        resolved.logsTail(LOG_LIMIT),
      ]);
      applySnapshot(initialSnapshot);
      logs.value = mergeLogs(logs.value, initialLogs, LOG_LIMIT);
    })();
  }
  return started;
}

async function withSnapshot(
  run: (resolved: ConsoleApi) => Promise<ConsoleSnapshot>,
): Promise<ConsoleSnapshot> {
  const resolved = await resolveApi();
  const next = await run(resolved);
  applySnapshot(next);
  return next;
}

export function setPaused(paused: boolean): Promise<ConsoleSnapshot> {
  return withSnapshot((resolved) => resolved.setPaused(paused));
}

export function setScreenSet(monitor: string, set: string): Promise<ConsoleSnapshot> {
  return withSnapshot((resolved) => resolved.setScreenSet(monitor, set));
}

export function removeBinding(index: number): Promise<ConsoleSnapshot> {
  return withSnapshot((resolved) => resolved.removeBinding(index));
}

export function retargetBinding(index: number, monitor: string): Promise<ConsoleSnapshot> {
  return withSnapshot((resolved) => resolved.retargetBinding(index, monitor));
}

export function rescanSets(): Promise<ConsoleSnapshot> {
  return withSnapshot((resolved) => resolved.rescanSets());
}

export function deleteSet(name: string): Promise<ConsoleSnapshot> {
  return withSnapshot((resolved) => resolved.deleteSet(name));
}

export function setAutostart(enabled: boolean): Promise<ConsoleSnapshot> {
  return withSnapshot((resolved) => resolved.setAutostart(enabled));
}

export async function importSets(paths: string[]): Promise<ImportResult> {
  const resolved = await resolveApi();
  const result = await resolved.importSet(paths);
  applySnapshot(result.snapshot);
  return result;
}

export async function openFolder(target: OpenFolderTarget, name?: string): Promise<void> {
  const resolved = await resolveApi();
  await resolved.openFolder(target, name);
}

export async function clearLogs(): Promise<void> {
  const resolved = await resolveApi();
  const cutoff = logs.value.reduce((max, entry) => Math.max(max, entry.seq), 0);
  await resolved.clearLogs();
  logs.value = keepLogsAfterSeq(logs.value, cutoff);
}

export function subscribeDragDrop(handler: (event: DragDropEvent) => void): Promise<Unlisten> {
  return resolveApi().then((resolved) => resolved.onDragDrop(handler));
}

export async function windowMinimize(): Promise<void> {
  const resolved = await resolveApi();
  await resolved.window.minimize();
}

export async function windowToggleMaximize(): Promise<void> {
  const resolved = await resolveApi();
  await resolved.window.toggleMaximize();
}

export async function windowClose(): Promise<void> {
  const resolved = await resolveApi();
  await resolved.window.close();
}

export async function windowIsMaximized(): Promise<boolean> {
  const resolved = await resolveApi();
  return resolved.window.isMaximized();
}

export function subscribeWindowResized(handler: () => void): Promise<Unlisten> {
  return resolveApi().then((resolved) => resolved.window.onResized(handler));
}
