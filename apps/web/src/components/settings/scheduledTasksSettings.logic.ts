import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import {
  EnvironmentId,
  type ProjectId,
  ScheduledTaskId,
  type ScheduledTaskSchedule,
  type ModelSelection,
  type ServerSettings,
} from "@t3tools/contracts";
import { scheduleTimeZoneLabel } from "@t3tools/client-runtime/scheduled-task-time-zone";
import { weekdayShortLabel as sharedWeekdayShortLabel } from "@t3tools/client-runtime/weekday-label";
import type { TimestampFormat } from "@t3tools/contracts/settings";
import { mSource, getLocale, msg, type Msg } from "gt-react";

import {
  resolveProjectSettings,
  type LegacyProjectSettingsFields,
} from "@t3tools/shared/projectSettings";
import type { MessageResolver } from "../../i18n/messages";
import type { ProviderInstanceEntry } from "../../providerInstances";
import {
  formatDateTimeTimestamp,
  formatRelativeTime,
  formatTimeOfDay,
} from "../../timestampFormat";

import type { ResolvedSettingsScope } from "./settingsScope";

/** Abbreviated weekday name, 0 = Sunday. */
export function weekdayShortLabel(day: number, locale: string = getLocale()): string {
  return sharedWeekdayShortLabel(day, locale);
}

export function scheduleLabel(
  schedule: ScheduledTaskSchedule,
  timestampFormat: TimestampFormat,
  timeZone?: string,
  runAt?: string | null,
  resolve: MessageResolver = mSource,
  locale: string = getLocale(),
): string {
  if (schedule.type === "webhook") return resolve(msg("On webhook"));
  if (schedule.type === "once") {
    return resolve(
      msg`Once, ${{ time: formatDateTimeTimestamp(schedule.runAt, timestampFormat) }}`,
    );
  }
  if (schedule.type === "interval") {
    const minutes = schedule.everyMs / 60_000;
    return Number.isInteger(minutes)
      ? resolve(msg`Every ${{ minutes }} min`)
      : resolve(msg`Every ${{ seconds: Math.round(schedule.everyMs / 1000) }} sec`);
  }
  const weekdays = [...new Set(schedule.weekdays ?? [])]
    .filter((day) => day >= 0 && day <= 6)
    .toSorted((a, b) => a - b);
  const time = formatTimeOfDay(schedule.timeOfDay, timestampFormat);
  const zone = scheduleTimeZoneLabel(timeZone, runAt);
  if (weekdays.length === 0 || weekdays.length === 7) {
    return zone === undefined
      ? resolve(msg`Daily at ${{ time }}`)
      : resolve(msg`Daily at ${{ time }} ${{ zone }}`);
  }
  if (weekdays.length === 5 && weekdays.every((day) => day >= 1 && day <= 5)) {
    return zone === undefined
      ? resolve(msg`Weekdays at ${{ time }}`)
      : resolve(msg`Weekdays at ${{ time }} ${{ zone }}`);
  }
  const days = weekdays.map((day) => weekdayShortLabel(day, locale)).join(", ");
  return zone === undefined
    ? resolve(msg`${{ days }} at ${{ time }}`)
    : resolve(msg`${{ days }} at ${{ time }} ${{ zone }}`);
}

export function matchesScheduledTaskScope(
  scope: ResolvedSettingsScope,
  environmentId: EnvironmentId,
  projectId: ProjectId,
): boolean {
  if (scope.kind === "unavailable" || !scope.environmentIds.includes(environmentId)) return false;
  if (scope.kind === "project" || scope.kind === "checkout") {
    return scope.members.some(
      (member) => member.environmentId === environmentId && member.id === projectId,
    );
  }
  return true;
}

const decodeEnvironmentId = Schema.decodeUnknownOption(EnvironmentId);
const decodeScheduledTaskId = Schema.decodeUnknownOption(ScheduledTaskId);

export function validateScheduledTasksSearch(raw: Record<string, unknown>): {
  environmentId?: EnvironmentId | undefined;
  taskId?: ScheduledTaskId | undefined;
} {
  // A present but invalid key decodes to explicit undefined so the router's search merge cannot
  // keep the raw value; an absent key stays absent so retainSettingsScope still carries the scope.
  return {
    ...(Object.hasOwn(raw, "environmentId")
      ? { environmentId: Option.getOrUndefined(decodeEnvironmentId(raw.environmentId)) }
      : {}),
    ...(Object.hasOwn(raw, "taskId")
      ? { taskId: Option.getOrUndefined(decodeScheduledTaskId(raw.taskId)) }
      : {}),
  };
}

const WEBHOOK_DELIVERY_LABELS: Record<string, string | Msg> = {
  dispatch_failed: msg("Run failed"),
  duplicate: msg({ context: "webhook delivery outcome" })`Duplicate`,
  coalesced: msg("Coalesced"),
  filtered: msg({ context: "webhook delivery outcome" })`Filtered`,
  rejected_signature: msg("Bad signature"),
  disabled: msg("Task paused"),
  rate_limited: msg("Rate limited"),
  expired: msg("Too old"),
};

export function webhookDeliveryLabel(
  delivery: {
    readonly outcome: string;
    readonly pendingWindow?: boolean | undefined;
  },
  resolve: MessageResolver = mSource,
) {
  if (delivery.outcome === "accepted") {
    return delivery.pendingWindow
      ? resolve(msg("Opened window"))
      : resolve(msg({ context: "webhook delivery outcome" })`Ran`);
  }
  const label = WEBHOOK_DELIVERY_LABELS[delivery.outcome];
  return label ? resolve(label) : delivery.outcome.replaceAll("_", " ");
}

export function scheduledTaskDefaultModel(
  settings: ServerSettings,
  project: (LegacyProjectSettingsFields & { readonly id: ProjectId }) | null,
  entries: readonly ProviderInstanceEntry[],
): ModelSelection | null {
  const available = entries.filter(
    (entry) =>
      entry.enabled &&
      entry.installed &&
      entry.isAvailable &&
      entry.snapshot.auth.status !== "unauthenticated",
  );
  const configured = resolveProjectSettings(settings, project?.id ?? null, project).settings
    .defaultModelSelection;
  for (const selection of [configured, settings.defaultModelSelection]) {
    if (
      selection &&
      available.some(
        (entry) =>
          entry.instanceId === selection.instanceId &&
          entry.models.find((model) => model.slug === selection.model)?.isLegacy !== true,
      )
    )
      return selection;
  }
  const models = available.flatMap((entry) =>
    entry.models
      .filter((model) => !model.isLegacy)
      .map((model) => ({ instanceId: entry.instanceId, model })),
  );
  const fallback = models.find(({ model }) => model.isDefault) ?? models[0];
  return fallback ? { instanceId: fallback.instanceId, model: fallback.model.slug } : null;
}

/**
 * A new task's project: a pinned open project, then any open one. An archived
 * project only when Settings is scoped to it, so that scope can still save.
 */
export function defaultScheduledTaskProjectId<
  TProject extends {
    readonly id: ProjectId;
    readonly pinnedAt?: string | null | undefined;
    readonly archivedAt?: string | null | undefined;
  },
>(scopedProjects: ReadonlyArray<TProject>, scope: ResolvedSettingsScope): ProjectId | "" {
  const open = scopedProjects.filter((project) => project.archivedAt == null);
  const scopedToProject = scope.kind === "project" || scope.kind === "checkout";
  return (
    (
      open.find((project) => project.pinnedAt != null) ??
      open[0] ??
      (scopedToProject ? scopedProjects[0] : undefined)
    )?.id ?? ""
  );
}

/** formatRelativeTime handles only the past; upcoming runs need future labels. */
export function scheduledRelativeLabel(
  value: string | null,
  nowMs: number,
  resolve: MessageResolver = mSource,
): string {
  if (!value) return resolve(msg("Not scheduled"));
  const diffMs = new Date(value).getTime() - nowMs;
  if (diffMs <= 0) {
    const relative = formatRelativeTime(value, nowMs, resolve);
    if (!relative) return resolve(msg("Not scheduled"));
    return relative.label;
  }
  const minutes = Math.ceil(diffMs / 60_000);
  if (minutes < 2) return resolve(msg("in under a minute"));
  if (minutes < 60) return resolve(msg`in ${{ minutes }}m`);
  const hours = Math.round(minutes / 60);
  if (hours < 24) return resolve(msg`in ${{ hours }}h`);
  return resolve(msg`in ${{ days: Math.round(hours / 24) }}d`);
}
