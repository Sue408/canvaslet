import { prefs } from "../prefs";
import { en } from "./en";
import { zh, type MessageKey } from "./zh";

export type { MessageKey };

export type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

export const t: Translate = (key, params) => {
  let text: string = prefs.lang === "en" ? en[key] : zh[key];
  if (params) {
    for (const [name, value] of Object.entries(params)) {
      text = text.split(`{${name}}`).join(String(value));
    }
  }
  return text;
};
