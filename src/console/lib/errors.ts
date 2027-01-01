import type { ConsoleError, ConsoleErrorCode } from "../api/contract";
import type { MessageKey, Translate } from "../i18n";

const ERROR_KEYS: Record<ConsoleErrorCode, MessageKey> = {
  config_invalid: "error.config_invalid",
  screen_not_found: "error.screen_not_found",
  screen_identity_missing: "error.screen_identity_missing",
  binding_out_of_range: "error.binding_out_of_range",
  binding_exists: "error.binding_exists",
  set_exists: "error.set_exists",
  set_not_folder: "error.set_not_folder",
  set_no_entry: "error.set_no_entry",
  set_name_invalid: "error.set_name_invalid",
  set_copy_failed: "error.set_copy_failed",
  set_delete_failed: "error.set_delete_failed",
  config_save_failed: "error.config_save_failed",
  open_failed: "error.open_failed",
  autostart_failed: "error.autostart_failed",
  unknown: "error.unknown",
};

function isKnownCode(code: string): code is ConsoleErrorCode {
  return Object.prototype.hasOwnProperty.call(ERROR_KEYS, code);
}

export function errorKey(code: ConsoleErrorCode): MessageKey {
  return ERROR_KEYS[code];
}

function fromRecord(value: Record<string, unknown>): ConsoleError | null {
  if (typeof value.code !== "string") return null;
  const detail = typeof value.detail === "string" ? value.detail : null;
  if (isKnownCode(value.code)) return { code: value.code, detail };
  return { code: "unknown", detail: detail ?? value.code };
}

export function normalizeError(error: unknown): ConsoleError {
  if (typeof error === "string") {
    const trimmed = error.trim();
    if (trimmed.startsWith("{")) {
      try {
        const parsed: unknown = JSON.parse(trimmed);
        if (parsed && typeof parsed === "object") {
          const normalized = fromRecord(parsed as Record<string, unknown>);
          if (normalized) return normalized;
        }
      } catch {
        // Not JSON; keep the original string as detail.
      }
    }
    return { code: "unknown", detail: error };
  }
  if (error && typeof error === "object") {
    const normalized = fromRecord(error as Record<string, unknown>);
    if (normalized) return normalized;
    if (error instanceof Error) return { code: "unknown", detail: error.message };
  }
  return { code: "unknown", detail: error == null ? null : String(error) };
}

export function errorText(error: ConsoleError, translate: Translate): string {
  const message = translate(errorKey(error.code));
  return error.detail ? translate("error.withDetail", { message, detail: error.detail }) : message;
}
