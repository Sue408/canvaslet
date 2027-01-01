import type { ConsoleApi } from "./contract";
import { tauriApi } from "./tauri";

let cached: Promise<ConsoleApi> | null = null;

export function getApi(): Promise<ConsoleApi> {
  if (!cached) {
    if ("__TAURI_INTERNALS__" in window) cached = Promise.resolve(tauriApi);
    else if (import.meta.env.DEV) cached = import("./mock").then((module) => module.createMockApi());
    else throw new Error("Canvaslet console requires the Tauri runtime");
  }
  return cached;
}
