import type { ConsoleError, ConsoleErrorCode, LogEntry, MonitorState } from "./contract";

export interface MockMonitor {
  name: string;
  id: string | null;
  number: number;
  primary: boolean;
  friendly: string;
  width: number;
  height: number;
  scale: number;
}

export interface MockBinding {
  target: string;
  set: string;
}

export interface MockSet {
  name: string;
  entry: string;
  updatedAt: number;
}

export const MONITORS: MockMonitor[] = [
  {
    name: "\\\\.\\DISPLAY1",
    id: "P24H2GC-EDID-001",
    number: 1,
    primary: true,
    friendly: "P24H2GC",
    width: 1920,
    height: 1080,
    scale: 1,
  },
  {
    name: "\\\\.\\DISPLAY2",
    id: "BOE-0A1F-EDID-002",
    number: 2,
    primary: false,
    friendly: "BOE 0A1F",
    width: 2560,
    height: 1600,
    scale: 1.5,
  },
];

export const LOG_TEMPLATES: Array<Pick<LogEntry, "level" | "module" | "text">> = [
  { level: "INFO", module: "bridge", text: "topic.push canvas=canvas-0-DISPLAY1 topic=time" },
  { level: "DEBUG", module: "asset", text: "asset.serve path=sets/epoch/index.html status=200" },
  { level: "INFO", module: "config", text: "config.reloaded bindings=3 launcher=1" },
  { level: "WARN", module: "desktop.hit", text: "hit.state regions=3 transparent=true" },
  { level: "INFO", module: "canvas", text: "canvas.fit label=canvas-0-DISPLAY1 size=1920x1080" },
  { level: "DEBUG", module: "desktop.hotplug", text: "hotplug.debounce pending=true" },
  { level: "INFO", module: "app", text: "app.heartbeat paused=false" },
  {
    level: "ERROR",
    module: "canvas",
    text: 'entry.failed set=sets/storm/index.html reason="entry not found"',
  },
];

export function clone<T>(value: T): T {
  return structuredClone(value);
}

export function sleep(ms = 150): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export function error(code: ConsoleErrorCode, detail: string | null = null): ConsoleError {
  return { code, detail };
}

function pad(value: number, width = 2): string {
  return String(value).padStart(width, "0");
}

export function logTime(at: number): string {
  const date = new Date(at);
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}.${pad(date.getMilliseconds(), 3)}`;
}

export function isValidSetName(name: string): boolean {
  if (!name || name === "." || name === "..") return false;
  for (const character of name) {
    if (character.charCodeAt(0) < 32) return false;
  }
  if (/[<>:"/\\|?*]/.test(name)) return false;
  if (/[ .]$/.test(name)) return false;
  const base = name.split(".")[0].toUpperCase();
  return !/^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$/.test(base);
}

export function matchesTarget(target: string, monitor: MockMonitor): boolean {
  if (target === "*") return true;
  if (target === "primary") return monitor.primary;
  if (target === "secondary") return !monitor.primary;
  if (target.startsWith("id:")) return target.slice(3) === monitor.id;
  const number = Number(target);
  return Number.isInteger(number) && number === monitor.number;
}

export function pinOf(target: string): MonitorState["pin"] {
  if (target === "primary") return "primary";
  if (target.startsWith("id:")) return "device";
  return "shared";
}

export function entryOf(name: string): string {
  return `sets/${name}/index.html`;
}

export function baseName(path: string): string {
  const normalized = path.replace(/\\/g, "/").replace(/\/+$/, "");
  return normalized.slice(normalized.lastIndexOf("/") + 1);
}
