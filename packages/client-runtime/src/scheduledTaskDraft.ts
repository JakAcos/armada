import {
  clampManagedRuntimeMode,
  isWebhookDedupeTemplate,
  MAX_WEBHOOK_DELIVERY_AGE_MINUTES,
  MIN_SCHEDULED_TASK_INTERVAL_MS,
  scheduledTaskThreadMode,
  type ManagedPolicySummary,
  type ModelSelection,
  type OrchestrationV2ThreadLaunchWorkspaceStrategy,
  type ProjectId,
  type ProviderInteractionMode,
  type RuntimeMode,
  type ScheduledTask,
  type ScheduledTaskId,
  type ScheduledTaskSendMode,
  type ScheduledTaskThreadMode,
  type ScheduledTaskUpsertInput,
  type ScheduledTaskUpsertSchedule,
  type ThreadId,
} from "@t3tools/contracts";
import * as DateTime from "effect/DateTime";
import { type M, mSource, msg } from "gt-i18n";
import {
  cannotInheritWebhookSettings,
  parseMaxDeliveryAge,
  parseWebhookFilterDrafts,
  webhookDedupeDraft,
  webhookDedupeDraftChanged,
  webhookFilterDrafts,
  webhookFilterDraftsChanged,
  type WebhookDedupeDraft,
  type WebhookFilterDraft,
} from "./scheduledTaskWebhook.ts";

export type ScheduleMode = "fixed" | "once" | "interval" | "webhook";
export type WorkspaceMode = "root" | "worktree" | "existing_worktree";

export interface DraftState extends WebhookDedupeDraft {
  readonly editingId: string | null;
  readonly title: string;
  readonly prompt: string;
  readonly enabled: boolean;
  readonly scheduleMode: ScheduleMode;
  readonly intervalMinutes: string;
  readonly timeOfDay: string;
  /** Local date and time as a `datetime-local` input value, such as 2026-11-02T15:00. */
  readonly runAt: string;
  /** The stored ISO run time, sent back unchanged when the field was not edited. */
  readonly savedRunAt: string;
  readonly weekdays: ReadonlySet<number>;
  readonly projectId: string;
  readonly threadId: string;
  /** The thread the form opened with, so a save can tell a cleared destination from an unbound one. */
  readonly savedThreadId: string;
  readonly threadMode: ScheduledTaskThreadMode;
  readonly sendMode: ScheduledTaskSendMode;
  readonly workspaceMode: WorkspaceMode;
  readonly baseRef: string;
  readonly startFromOrigin: boolean;
  readonly existingWorktreePath: string;
  readonly modelSelection: ModelSelection | null;
  readonly runtimeMode: RuntimeMode;
  readonly interactionMode: ProviderInteractionMode;
  readonly gateScript: string;
  readonly signatureEnabled: boolean;
  readonly signatureHeader: string;
  readonly signatureEncoding: "hex" | "base64";
  readonly signaturePrefix: string;
  /** Write-only: empty keeps the secret already stored on the server. */
  readonly signatureSecret: string;
  readonly maxDeliveryAgeMinutes: string;
  readonly filters: ReadonlyArray<WebhookFilterDraft>;
  /** The filter rows the form opened with. */
  readonly savedFilters: ReadonlyArray<WebhookFilterDraft>;
}

const WEBHOOK_SIGNATURE_DEFAULTS = {
  signatureHeader: "x-hub-signature-256",
  signatureEncoding: "hex",
  signaturePrefix: "sha256=",
} as const;

export const EMPTY_TASK_DRAFT: DraftState = {
  editingId: null,
  title: "",
  prompt: "",
  enabled: true,
  scheduleMode: "fixed",
  intervalMinutes: "15",
  timeOfDay: "09:00",
  runAt: "",
  savedRunAt: "",
  weekdays: new Set([1, 2, 3, 4, 5]),
  projectId: "",
  threadId: "",
  savedThreadId: "",
  threadMode: "new_thread",
  sendMode: "queue",
  workspaceMode: "worktree",
  baseRef: "",
  startFromOrigin: true,
  existingWorktreePath: "",
  modelSelection: null,
  runtimeMode: "full-access",
  interactionMode: "default",
  gateScript: "",
  signatureEnabled: false,
  ...WEBHOOK_SIGNATURE_DEFAULTS,
  signatureSecret: "",
  maxDeliveryAgeMinutes: "",
  replayKey: "",
  coalesceKey: "",
  coalesceWindowSeconds: "",
  filters: [],
  savedFilters: [],
};

/** Formats a date as a `datetime-local` input value in the client's time zone. */
export function toDateTimeLocalValue(date: Date): string {
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function scheduleDraftErrors(draft: DraftState, resolve: M = mSource) {
  const invalidRunTime = (description: string) => [
    { title: resolve(msg("Invalid run time")), description },
  ];
  if (draft.scheduleMode === "once") {
    const at = Date.parse(draft.runAt);
    if (!Number.isFinite(at)) return invalidRunTime(resolve(msg("Pick a date and time.")));
    const runAt = DateTime.toDate(DateTime.makeUnsafe(at));
    // A time skipped by a daylight saving change parses to a different clock time.
    if (toDateTimeLocalValue(runAt) !== draft.runAt)
      return invalidRunTime(resolve(msg("That time does not exist in your time zone.")));
    return [];
  }
  if (draft.scheduleMode === "fixed" && !draft.timeOfDay)
    return invalidRunTime(resolve(msg("Pick a time.")));
  if (draft.scheduleMode !== "webhook") return [];
  if (parseMaxDeliveryAge(draft.maxDeliveryAgeMinutes) === undefined)
    return [
      {
        title: resolve(msg("Invalid age limit")),
        description: resolve(
          msg`Enter whole minutes from 1 to ${{ max: MAX_WEBHOOK_DELIVERY_AGE_MINUTES }}, or leave it blank.`,
        ),
      },
    ];
  const errors: Array<{ title: string; description: string }> = [];
  for (const [description, value] of [
    [msg("Duplicate request key must contain a valid request placeholder."), draft.replayKey],
    [msg("Coalesce key must contain a valid request placeholder."), draft.coalesceKey],
  ] as const) {
    if (value.trim() && !isWebhookDedupeTemplate(value.trim()))
      errors.push({
        title: resolve(msg("Invalid webhook settings")),
        description: resolve(description),
      });
  }
  const window = draft.coalesceWindowSeconds.trim();
  if (window && (!Number.isInteger(Number(window)) || Number(window) < 10 || Number(window) > 3600))
    errors.push({
      title: resolve(msg("Invalid webhook settings")),
      description: resolve(msg("Coalesce window must be whole seconds from 10 to 3600.")),
    });
  return errors;
}

export function scheduleFromDraft(
  draft: DraftState,
  m: M = mSource,
  sendWebhookSettings = false,
): ScheduledTaskUpsertSchedule | null {
  if (scheduleDraftErrors(draft, m).length > 0) return null;
  if (draft.scheduleMode === "once") {
    const saved = draft.savedRunAt ? DateTime.toDate(DateTime.makeUnsafe(draft.savedRunAt)) : null;
    if (saved !== null && toDateTimeLocalValue(saved) === draft.runAt)
      return { type: "once", runAt: draft.savedRunAt };
    // A `datetime-local` value has no offset. In an hour that repeats when clocks go
    // back, keep the saved time's offset; otherwise Date reads it as local time.
    const withSavedOffset =
      saved === null
        ? null
        : DateTime.toDate(
            DateTime.makeUnsafe(Date.parse(`${draft.runAt}Z`) + saved.getTimezoneOffset() * 60_000),
          );
    return {
      type: "once",
      runAt:
        withSavedOffset !== null && toDateTimeLocalValue(withSavedOffset) === draft.runAt
          ? withSavedOffset.toISOString()
          : DateTime.formatIso(DateTime.makeUnsafe(Date.parse(draft.runAt))),
    };
  }
  if (draft.scheduleMode === "webhook") {
    const maxDeliveryAgeMinutes = parseMaxDeliveryAge(draft.maxDeliveryAgeMinutes);
    const replayKey = draft.replayKey.trim();
    const coalesceKey = draft.coalesceKey.trim();
    const coalesceWindowSeconds = draft.coalesceWindowSeconds.trim()
      ? Number(draft.coalesceWindowSeconds)
      : undefined;
    if (maxDeliveryAgeMinutes === undefined) return null;
    const parsedFilters = parseWebhookFilterDrafts(draft.filters);
    if (!("filters" in parsedFilters)) return null;
    const secret = draft.signatureSecret.trim();
    return {
      type: "webhook",
      signature: draft.signatureEnabled
        ? {
            header: draft.signatureHeader.trim(),
            encoding: draft.signatureEncoding,
            prefix: draft.signaturePrefix,
            ...(secret ? { secret } : {}),
          }
        : null,
      maxDeliveryAgeMinutes,
      ...(sendWebhookSettings || webhookDedupeDraftChanged(draft)
        ? {
            dedupe: {
              ...(replayKey ? { replayKey } : {}),
              ...(coalesceKey ? { coalesceKey } : {}),
              ...(coalesceWindowSeconds === undefined ? {} : { coalesceWindowSeconds }),
            },
          }
        : {}),
      // Only edited filters are sent; the server keeps the stored ones otherwise.
      ...(sendWebhookSettings || webhookFilterDraftsChanged(draft.savedFilters, draft.filters)
        ? { filters: parsedFilters.filters }
        : {}),
    };
  }
  if (draft.scheduleMode === "interval") {
    const everyMs = Math.round(Number(draft.intervalMinutes) * 60_000);
    return { type: "interval", everyMs };
  }
  const selectedEveryDay = draft.weekdays.size === 0 || draft.weekdays.size === 7;
  return {
    type: "fixed_time",
    timeOfDay: draft.timeOfDay,
    ...(selectedEveryDay ? {} : { weekdays: [...draft.weekdays].sort() }),
  };
}

function workspaceDraft(strategy: ScheduledTask["workspaceStrategy"]) {
  return {
    workspaceMode: strategy.type,
    baseRef: strategy.type === "worktree" ? strategy.baseRef : "",
    startFromOrigin: strategy.type === "worktree" ? (strategy.startFromOrigin ?? false) : true,
    existingWorktreePath: strategy.type === "existing_worktree" ? strategy.worktreePath : "",
  } satisfies Partial<DraftState>;
}

export function taskToDraft(task: ScheduledTask): DraftState {
  const schedule = task.schedule;
  const filters = webhookFilterDrafts(schedule.type === "webhook" ? schedule.filters : undefined);
  const weekdays =
    schedule.type === "fixed_time" && schedule.weekdays && schedule.weekdays.length > 0
      ? new Set(schedule.weekdays)
      : new Set([0, 1, 2, 3, 4, 5, 6]);
  return {
    editingId: task.id,
    title: task.title,
    prompt: task.prompt,
    enabled: task.enabled,
    scheduleMode: schedule.type === "fixed_time" ? "fixed" : schedule.type,
    intervalMinutes:
      schedule.type === "interval" ? String(Math.max(1, schedule.everyMs / 60_000)) : "15",
    // A time input shows nothing for an unpadded hour such as 9:05, which agents may save.
    timeOfDay: schedule.type === "fixed_time" ? schedule.timeOfDay.padStart(5, "0") : "09:00",
    runAt:
      schedule.type === "once"
        ? toDateTimeLocalValue(DateTime.toDate(DateTime.makeUnsafe(schedule.runAt)))
        : "",
    savedRunAt: schedule.type === "once" ? schedule.runAt : "",
    weekdays,
    projectId: task.projectId,
    threadId: task.threadId ?? "",
    savedThreadId: task.threadId ?? "",
    threadMode: scheduledTaskThreadMode(task),
    sendMode: task.sendMode,
    ...workspaceDraft(task.workspaceStrategy),
    modelSelection: task.modelSelection,
    runtimeMode: task.runtimeMode,
    interactionMode: task.interactionMode,
    gateScript: task.gateScript ?? "",
    ...(schedule.type === "webhook" && schedule.signature !== null
      ? {
          signatureEnabled: true,
          signatureHeader: schedule.signature.header,
          signatureEncoding: schedule.signature.encoding,
          signaturePrefix: schedule.signature.prefix,
        }
      : { signatureEnabled: false, ...WEBHOOK_SIGNATURE_DEFAULTS }),
    signatureSecret: "",
    ...webhookDedupeDraft(schedule.type === "webhook" ? schedule.dedupe : undefined),
    maxDeliveryAgeMinutes:
      schedule.type === "webhook" && schedule.maxDeliveryAgeMinutes != null
        ? String(schedule.maxDeliveryAgeMinutes)
        : "",
    filters,
    savedFilters: filters,
  };
}

/** Leaves the thread but keeps the mode. Matches MCP: new threads stay out of the shared checkout. */
export function unbindDraftFromThread(draft: DraftState): DraftState {
  if (!draft.threadId) return draft;
  return {
    ...draft,
    threadId: "",
    ...(draft.workspaceMode === "root"
      ? { workspaceMode: "worktree" as const, startFromOrigin: true }
      : {}),
  };
}

/** Back in the task's own project, its saved thread and workspace return; a read-only picker can't offer them. */
export function changeDraftProject(
  draft: DraftState,
  projectId: string,
  saved: Pick<ScheduledTask, "projectId" | "threadId" | "workspaceStrategy"> | null = null,
): DraftState {
  if (projectId === draft.projectId) return draft;
  if (saved && projectId === saved.projectId) {
    const restored = {
      ...draft,
      ...workspaceDraft(saved.workspaceStrategy),
      projectId,
      threadId: saved.threadId ?? "",
    };
    return draft.threadMode === "new_thread" ? unbindDraftFromThread(restored) : restored;
  }
  return { ...unbindDraftFromThread(draft), projectId, baseRef: "", existingWorktreePath: "" };
}

export function prepareScheduledTask(
  draft: DraftState,
  options: {
    projectId: ProjectId;
    selection: ModelSelection;
    task: ScheduledTask | null | undefined;
    liveTask: ScheduledTask | null | undefined;
    worktreeBaseRef: string;
    offersThreadModes: boolean;
    offersOnce: boolean;
    offersGateScripts: boolean;
    policy: ManagedPolicySummary | undefined;
  },
  messages: M = mSource,
):
  | { input: ScheduledTaskUpsertInput }
  | { errors: ReadonlyArray<{ title: string; description: string }> } {
  const {
    projectId,
    selection,
    task,
    liveTask,
    worktreeBaseRef,
    offersThreadModes,
    offersOnce,
    offersGateScripts,
    policy,
  } = options;
  const fail = (title: string, description: string) => ({ errors: [{ title, description }] });
  if (draft.scheduleMode === "webhook") {
    const parsedFilters = parseWebhookFilterDrafts(draft.filters, messages);
    if ("error" in parsedFilters) return fail(messages(msg("Invalid filter")), parsedFilters.error);
  }
  const schedule = scheduleFromDraft(
    draft,
    messages,
    cannotInheritWebhookSettings(task?.schedule.type, liveTask?.schedule.type),
  );
  if (schedule === null) return { errors: scheduleDraftErrors(draft, messages) };
  if (
    schedule.type === "webhook" &&
    schedule.signature &&
    (!schedule.signature.header ||
      (!schedule.signature.secret &&
        !(liveTask?.schedule.type === "webhook" && liveTask.webhook?.hasSecret)))
  )
    return fail(
      messages(msg("Signing secret is required")),
      messages(msg("Enter the signature header and secret.")),
    );
  if (
    schedule.type === "interval" &&
    (!Number.isSafeInteger(schedule.everyMs) || schedule.everyMs < MIN_SCHEDULED_TASK_INTERVAL_MS)
  )
    return fail(
      messages(msg("Invalid interval")),
      messages(msg("Enter an interval of at least one minute.")),
    );
  if (schedule.type === "once" && !offersOnce)
    return fail(
      messages(msg("Once is not available here")),
      messages(
        msg(
          "This environment runs an older T3 Code. Update it to schedule a one-time task, or pick another schedule.",
        ),
      ),
    );
  if (draft.workspaceMode === "existing_worktree" && !draft.existingWorktreePath.trim())
    return fail(
      messages(msg("Checkout path is required")),
      messages(msg("Enter the path of the checkout to run in.")),
    );
  const workspaceStrategy: OrchestrationV2ThreadLaunchWorkspaceStrategy =
    draft.workspaceMode === "root"
      ? { type: "root" }
      : draft.workspaceMode === "existing_worktree"
        ? { type: "existing_worktree", worktreePath: draft.existingWorktreePath.trim() }
        : {
            type: "worktree",
            baseRef: worktreeBaseRef,
            startFromOrigin: draft.startFromOrigin,
          };
  const input: ScheduledTaskUpsertInput = {
    ...(draft.editingId ? { id: draft.editingId as ScheduledTaskId, requireExisting: true } : {}),
    title: draft.title.trim(),
    prompt: draft.prompt.trim(),
    enabled: draft.enabled,
    schedule,
    projectId,
    threadId: draft.threadId ? (draft.threadId as ThreadId) : null,
    ...(draft.threadId === "" && draft.savedThreadId !== "" ? { unbindThread: true } : {}),
    ...(offersThreadModes ? { threadMode: draft.threadMode } : {}),
    // Only an edited mode is sent, so a stale form keeps a mode changed elsewhere.
    ...(draft.sendMode === (task?.sendMode ?? "queue") ? {} : { sendMode: draft.sendMode }),
    workspaceStrategy,
    modelSelection: selection,
    runtimeMode: clampManagedRuntimeMode(policy, draft.runtimeMode) ?? draft.runtimeMode,
    interactionMode: draft.interactionMode,
    ...(offersGateScripts ? { gateScript: draft.gateScript.trim() || null } : {}),
    creationSource: "web",
  };
  return { input };
}
