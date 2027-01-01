import { afterEach, describe, expect, it } from "vitest";
import { ERROR_CODES } from "../api/contract";
import { en } from "../i18n/en";
import { t } from "../i18n";
import { prefs } from "../prefs";
import { zh } from "../i18n/zh";
import { errorKey, errorText, normalizeError } from "./errors";

afterEach(() => {
  prefs.lang = "zh";
});

describe("error code mapping", () => {
  it("maps every contract error code to zh and en messages", () => {
    for (const code of ERROR_CODES) {
      const key = errorKey(code);
      expect(zh[key], code).toBeTruthy();
      expect(en[key], code).toBeTruthy();
    }
  });

  it("formats localized errors with optional detail", () => {
    expect(errorText({ code: "set_exists", detail: null }, t)).toBe("同名组件集已存在");
    expect(errorText({ code: "set_exists", detail: "sets/demo" }, t)).toBe(
      "同名组件集已存在：sets/demo",
    );
    prefs.lang = "en";
    expect(errorText({ code: "binding_exists", detail: null }, t)).toBe(
      "This screen already has a pinned rule",
    );
    expect(errorText({ code: "binding_exists", detail: "id:x" }, t)).toBe(
      "This screen already has a pinned rule: id:x",
    );
  });
});

describe("normalizeError", () => {
  it("keeps known structured errors", () => {
    expect(normalizeError({ code: "config_invalid", detail: "bad toml" })).toEqual({
      code: "config_invalid",
      detail: "bad toml",
    });
    expect(normalizeError({ code: "set_no_entry" })).toEqual({
      code: "set_no_entry",
      detail: null,
    });
  });

  it("maps unknown structured codes to unknown and preserves detail", () => {
    expect(normalizeError({ code: "mystery", detail: "oops" })).toEqual({
      code: "unknown",
      detail: "oops",
    });
    expect(normalizeError({ code: "mystery" })).toEqual({ code: "unknown", detail: "mystery" });
  });

  it("parses JSON encoded errors", () => {
    expect(normalizeError('{"code":"open_failed","detail":"denied"}')).toEqual({
      code: "open_failed",
      detail: "denied",
    });
  });

  it("falls back to raw strings and native errors", () => {
    expect(normalizeError("boom")).toEqual({ code: "unknown", detail: "boom" });
    expect(normalizeError("{not json")).toEqual({ code: "unknown", detail: "{not json" });
    expect(normalizeError(new Error("failed"))).toEqual({ code: "unknown", detail: "failed" });
    expect(normalizeError(null)).toEqual({ code: "unknown", detail: null });
  });
});
