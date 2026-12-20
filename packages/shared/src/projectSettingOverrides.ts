import {
  isNullableProjectSettingsOverride,
  PROJECT_SCOPED_SERVER_SETTING_KEYS,
  type ProjectId,
  type ProjectScopedServerSettingKey,
  type ProjectSettingsOverrides,
  type ServerSettings,
  type ServerSettingsPatch,
} from "@t3tools/contracts";
import * as Equal from "effect/Equal";
import { clearProjectSettingsOverrides, resolveProjectSettings } from "./projectSettings.ts";
import { customWorktreeCleanup } from "./storageCleanup.ts";

const PROJECT_SCOPED_KEYS = new Set<string>(PROJECT_SCOPED_SERVER_SETTING_KEYS);

export function isProjectScopedSettingKey(key: string): key is ProjectScopedServerSettingKey {
  return PROJECT_SCOPED_KEYS.has(key);
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** The fields of an object setting a row edits: one, or several (the rest belong to other rows). */
export type SettingField = string | readonly string[];

/** A row's part of an object setting value; any other value comes back as is. */
export function pickSettingField(value: unknown, field: SettingField | undefined): unknown {
  if (field === undefined || typeof value !== "object" || value === null) return value;
  const record = value as Record<string, unknown>;
  return typeof field === "string"
    ? record[field]
    : Object.fromEntries(field.map((name) => [name, record[name]]));
}

/** For a row that edits one field of an object setting, an override counts only when that field differs. */
export function overrideChangesField(
  override: unknown,
  inherited: unknown,
  field: SettingField | undefined,
): boolean {
  if (field === undefined) return true;
  return !Equal.equals(pickSettingField(override, field), pickSettingField(inherited, field));
}

/** A row that edits fields of an object setting resets only those fields, keeping the rest of the override. */
export function clearProjectOverrideField(
  settings: ServerSettings,
  projectId: ProjectId,
  keys: readonly ProjectScopedServerSettingKey[],
  field: SettingField | undefined,
): ProjectSettingsOverrides | null {
  const current = settings.projectSettingsOverrides[projectId];
  if (field === undefined || current === undefined) {
    return clearProjectSettingsOverrides(settings, projectId, keys);
  }
  const names = typeof field === "string" ? [field] : field;
  const next: Record<string, unknown> = { ...current };
  for (const key of keys) {
    const override = next[key];
    const inherited: unknown = settings[key];
    if (
      typeof override === "object" &&
      override !== null &&
      typeof inherited === "object" &&
      inherited !== null &&
      names.every((name) => Object.hasOwn(inherited, name))
    ) {
      const kept = { ...override, ...(pickSettingField(inherited, names) as object) };
      if (!Equal.equals(kept, inherited)) {
        next[key] = kept;
        continue;
      }
    }
    delete next[key];
  }
  return Object.keys(next).length === 0 ? null : (next as ProjectSettingsOverrides);
}

/** One project's override entry with a settings patch applied, as a whole entry the server stores. */
export function applyProjectOverridesPatch(
  current: ProjectSettingsOverrides,
  settings: ServerSettings,
  projectId: ProjectId,
  patch: ServerSettingsPatch,
): ProjectSettingsOverrides {
  // Override entries store whole objects; complete partial patches from each target's effective
  // value.
  const effective = resolveProjectSettings(settings, projectId).settings;
  const next: Record<string, unknown> = { ...current };
  for (const [key, value] of Object.entries<unknown>(patch)) {
    if (key === "worktreeCleanup" && patch.worktreeCleanup != null) {
      next[key] =
        patch.worktreeCleanup.mode === "custom"
          ? customWorktreeCleanup(settings, projectId, patch.worktreeCleanup.rules)
          : { mode: "off" };
      continue;
    }
    // Inherit sends null; remove overrides whose keys cannot store null.
    if (
      value === null &&
      !isNullableProjectSettingsOverride(key as ProjectScopedServerSettingKey)
    ) {
      delete next[key];
      continue;
    }
    const base: unknown = effective[key as keyof ServerSettings];
    // A new model must not inherit the previous model's options.
    if (
      isPlainObject(value) &&
      isPlainObject(base) &&
      (key === "defaultModelSelection" ||
        key === "sourceControlWriterModelSelection" ||
        key === "reviewGuideModelSelection" ||
        key === "textGenerationModelSelection") &&
      (value.instanceId !== undefined || value.model !== undefined)
    ) {
      next[key] = { instanceId: base.instanceId, model: base.model, ...value };
      continue;
    }
    next[key] = isPlainObject(value) && isPlainObject(base) ? { ...base, ...value } : value;
  }
  return next as ProjectSettingsOverrides;
}
