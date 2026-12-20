import { formatByteSize, formatFixed as formatFixedIn } from "@t3tools/shared/localeNumber";

import { getFormattingLocale } from "../i18n/runtime";

export function formatFixed(value: number, digits: number): string {
  return formatFixedIn(value, digits, getFormattingLocale());
}

export function formatBytes(value: number): string {
  return formatByteSize(value, getFormattingLocale());
}
