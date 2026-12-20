import type {
  ProjectId,
  ServerSettings,
  StorageCleanupReportEntry,
  StorageCleanupSettings,
  WorktreeCleanupRules,
} from "@t3tools/contracts";
import { type ResolvedProjectSettings, resolveWorktreeCleanup } from "./projectSettings.ts";

export const MAX_RETENTION_DAYS = 3650;
/** The age a retention rule offers when it is switched on, before anything is saved. */
export const FIRST_RETENTION_DAYS = 8;

export function clampRetentionDays(days: number, minimum = 1): number {
  return Math.min(MAX_RETENTION_DAYS, Math.max(minimum, Math.round(days)));
}

function worktreeCleanupRulesEnabled(rules: WorktreeCleanupRules): boolean {
  return (
    rules.worktreeAfterDays !== null ||
    rules.worktreeSettledAfterDays !== null ||
    rules.worktreeOnMerge ||
    rules.worktreeOnDelete ||
    rules.worktreeUnchanged
  );
}

/** Whether a cleanup run has anything to act on: a retention age, or a worktree rule anywhere. */
export function hasStorageCleanupRules(settings: ServerSettings): boolean {
  return (
    settings.storageCleanup.browserArtifactsAfterDays !== null ||
    settings.storageCleanup.logsAfterDays !== null ||
    worktreeCleanupRulesEnabled(resolveWorktreeCleanup(settings, null)) ||
    Object.values(settings.projectSettingsOverrides).some(
      (override) =>
        override.worktreeCleanup?.mode === "custom" &&
        worktreeCleanupRulesEnabled(override.worktreeCleanup.rules),
    )
  );
}

export type WorktreeCleanupMode = "inherit" | "off" | "custom";

/** A project's own cleanup choice; anything not set on the project inherits the environment's. */
export function worktreeCleanupMode(
  resolved: Pick<ResolvedProjectSettings, "settings" | "sources"> | null,
): WorktreeCleanupMode {
  return resolved?.sources.worktreeCleanup === "project"
    ? (resolved.settings.worktreeCleanup?.mode ?? "inherit")
    : "inherit";
}

/** Policies are stored whole, so a partial rule change is completed from the rules in effect. */
export function customWorktreeCleanup(
  settings: ServerSettings,
  projectId: ProjectId | null,
  rules: Partial<WorktreeCleanupRules>,
) {
  return {
    mode: "custom" as const,
    rules: { ...resolveWorktreeCleanup(settings, projectId), ...rules },
  };
}

/** An environment's own `worktreeCleanup` policy wins over `storageCleanup`, so rule changes go to both. */
export function environmentWorktreeCleanupPatch(
  settings: ServerSettings,
  patch: Partial<StorageCleanupSettings>,
) {
  const rules = Object.fromEntries(
    Object.entries(patch).filter(([key]) => key.startsWith("worktree")),
  ) as Partial<WorktreeCleanupRules>;
  return settings.worktreeCleanup != null && Object.keys(rules).length > 0
    ? { worktreeCleanup: customWorktreeCleanup(settings, null, rules) }
    : {};
}

/** The folder a report entry names: a worktree no thread owns by its full path, others by name. */
export function storageCleanupEntryFolder(entry: StorageCleanupReportEntry): string | null {
  if (entry.kind !== "worktree" || entry.path === null) return null;
  if (entry.threadId === null) return entry.path;
  const segments = entry.path.split(/[\\/]/).filter(Boolean);
  return segments[segments.length - 1] ?? null;
}

/** What a report entry measured, or null when it shows no size. */
export function storageCleanupEntrySize(
  entry: StorageCleanupReportEntry,
): { readonly files: number | null; readonly bytes: number | null } | null {
  if (entry.outcome !== "removed" && !(entry.outcome === "kept" && entry.bytes !== null))
    return null;
  return { files: entry.kind !== "worktree" ? entry.files : null, bytes: entry.bytes };
}
