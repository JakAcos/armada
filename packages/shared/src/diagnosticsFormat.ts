import { mSource, msg } from "gt-i18n";
import type { M } from "gt-i18n";

import { formatFixed } from "./localeNumber.ts";

/** The resource history periods diagnostics offers, with the bucket size each is read in. */
export const RESOURCE_HISTORY_WINDOWS = [
  { windowMs: 5 * 60_000, bucketMs: 30_000 },
  { windowMs: 15 * 60_000, bucketMs: 60_000 },
  { windowMs: 30 * 60_000, bucketMs: 2 * 60_000 },
  { windowMs: 60 * 60_000, bucketMs: 5 * 60_000 },
] as const;

let processNameGraphemes: Intl.Segmenter | undefined;

export function formatDiagnosticsDuration(value: number, locale?: string): string {
  const milliseconds = Math.round(value);
  if (milliseconds < 1_000) return `${milliseconds} ms`;
  const digits = value >= 10_000 ? 1 : 2;
  const seconds = Number((value / 1_000).toFixed(digits));
  return `${formatFixed(seconds, Number.isInteger(seconds) ? 0 : digits, locale)} s`;
}

export function formatProcessName({
  command,
  name,
}: {
  readonly command: string;
  readonly name?: string;
}): string {
  if (name) return name;
  const firstToken = command.trim().split(/\s+/)[0];
  if (!firstToken) return command;
  const normalized = firstToken.replace(/^['"]|['"]$/g, "");
  const segments = normalized.split(/[\\/]/).filter(Boolean);
  return segments.at(-1) ?? normalized;
}

export function formatShortProcessName(process: {
  readonly command: string;
  readonly name?: string;
}): string {
  const name = formatProcessName(process);
  if (name.length <= 42) return name;
  // Created on first use: Hermes lacks Intl.Segmenter and only desktop and web shorten names.
  // oxlint-disable-next-line t3code/no-hermes-unsupported-apis -- web and desktop only
  processNameGraphemes ??= new Intl.Segmenter(undefined, { granularity: "grapheme" });
  const end = processNameGraphemes.segment(name).containing(39)?.index ?? 39;
  return `${name.slice(0, end)}...`;
}

export function formatProcessType(
  process: { readonly depth: number; readonly command: string },
  resolve: M = mSource,
): string {
  if (process.depth > 0) return resolve(msg("Subprocess"));
  if (/\b(codex|claude|opencode|cursor)\b/i.test(process.command))
    return resolve(msg({ context: "process type" })`Agent`);
  return resolve(msg({ context: "process type" })`Process`);
}

/** Indent for each resource history row: the server root flush left, its children from one level. */
export function resourceHistoryVisualDepths(
  processes: ReadonlyArray<{ readonly depth: number; readonly isServerRoot: boolean }>,
): ReadonlyArray<number> {
  const shallowestChildDepth = processes.reduce<number | null>((minDepth, process) => {
    if (process.isServerRoot) return minDepth;
    return minDepth === null ? process.depth : Math.min(minDepth, process.depth);
  }, null);
  return processes.map((process) =>
    process.isServerRoot || shallowestChildDepth === null
      ? 0
      : Math.max(1, process.depth - shallowestChildDepth + 1),
  );
}

/** Older servers explain a refused signal to a process that already exited this way. */
export function isStaleProcessSignalMessage(message: string | undefined): boolean {
  return message?.includes("not a live descendant") ?? false;
}

export function formatCpuPercent(value: number, locale?: string): string {
  // Round like toFixed first: ICU rounds ties such as 0.15 up to 0.2.
  return formatFixed(Number(value.toFixed(1)), 1, locale);
}

export function formatCpuTime(seconds: number, resolve: M = mSource, locale?: string): string {
  const format = (value: number, digits: number) =>
    formatFixed(value, Number.isInteger(value) ? 0 : digits, locale);
  // Pick the unit after rounding so 59.97 seconds never renders as "60s".
  const secondDigits = seconds >= 10 ? 1 : 2;
  const shortSeconds = Number(seconds.toFixed(secondDigits));
  if (shortSeconds < 60) {
    return resolve(
      msg({ context: "CPU time in seconds" })`${{ value: format(shortSeconds, secondDigits) }}s`,
    );
  }
  const minutes = seconds / 60;
  const minuteDigits = minutes >= 10 ? 1 : 2;
  const shortMinutes = Number(minutes.toFixed(minuteDigits));
  if (shortMinutes < 60) {
    return resolve(
      msg({ context: "CPU time in minutes" })`${{ value: format(shortMinutes, minuteDigits) }}m`,
    );
  }
  return resolve(
    msg({
      context: "CPU time in hours",
    })`${{ value: format(Number((seconds / 3_600).toFixed(2)), 2) }}h`,
  );
}

export function formatHistoryWindowLabel(windowMs: number, resolve: M = mSource): string {
  const minutes = Math.round(windowMs / 60_000);
  const hours = Math.round(minutes / 60);
  return minutes < 60
    ? resolve(msg({ context: "diagnostics history period in minutes" })`${{ value: minutes }}m`)
    : resolve(msg({ context: "diagnostics history period in hours" })`${{ value: hours }}h`);
}
