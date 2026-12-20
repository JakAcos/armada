import { formatDiagnosticsDuration as formatDiagnosticsDurationIn } from "@t3tools/shared/diagnosticsFormat";

import { getFormattingLocale } from "../../i18n/runtime";

export function formatDiagnosticsDuration(value: number): string {
  return formatDiagnosticsDurationIn(value, getFormattingLocale());
}
