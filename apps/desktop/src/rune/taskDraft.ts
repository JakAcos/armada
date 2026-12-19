import {
  EMPTY_TASK_DRAFT,
  type DraftState,
  prepareScheduledTask,
  taskToDraft,
  toDateTimeLocalValue,
} from "@t3tools/client-runtime/scheduled-task-draft";
import { weekdayShortLabel } from "@t3tools/client-runtime/weekday-label";
import { nextLocalHour } from "@t3tools/client-runtime/scheduled-task-time-zone";
import {
  ModelSelection,
  ProjectId,
  ProviderInteractionMode,
  RuntimeMode,
  type ScheduledTask,
  ScheduledTaskSendMode,
  ScheduledTaskThreadMode,
  ScheduledTaskUpsertInput,
  type ScheduledTaskUpsertSchedule,
  type ServerConfig,
  managedCapabilityDenial,
  reportedScheduledRunStatus,
} from "@t3tools/contracts";
import * as DateTime from "effect/DateTime";
import * as Schema from "effect/Schema";
import * as Struct from "effect/Struct";

export const Fields = Schema.Struct({
  title: Schema.String,
  prompt: Schema.String,
  enabled: Schema.Boolean,
  scheduleMode: Schema.Literals(["fixed", "interval", "once", "webhook"]),
  weekdays: Schema.Array(Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 6 }))),
  intervalMinutes: Schema.String,
  runAt: Schema.String,
  timeOfDay: Schema.String,
  projectId: ProjectId,
  modelSelection: ModelSelection,
  runtimeMode: RuntimeMode,
  interactionMode: ProviderInteractionMode,
  threadId: Schema.String,
  threadMode: ScheduledTaskThreadMode,
  sendMode: ScheduledTaskSendMode,
  workspaceMode: Schema.Literals(["root", "worktree", "existing_worktree"]),
  existingWorktreePath: Schema.String,
  baseRef: Schema.String,
  startFromOrigin: Schema.Boolean,
  gateScript: Schema.String,
  signatureEnabled: Schema.Boolean,
  signatureHeader: Schema.String,
  signatureEncoding: Schema.Literals(["hex", "base64"]),
  signaturePrefix: Schema.String,
  signatureSecret: Schema.String,
  maxDeliveryAgeMinutes: Schema.String,
  replayKey: Schema.String,
  coalesceKey: Schema.String,
  coalesceWindowSeconds: Schema.String,
  filters: Schema.Array(
    Schema.Struct({
      path: Schema.String,
      op: Schema.Literals(["equals", "notEquals", "in", "startsWith", "exists"]),
      value: Schema.String,
    }),
  ),
});

function editable(draft: DraftState) {
  const fields = Struct.omit(draft, [
    "editingId",
    "savedThreadId",
    "savedRunAt",
    "savedFilters",
    "savedReplayKey",
    "savedCoalesceKey",
    "savedCoalesceWindowSeconds",
  ]);
  return { ...fields, weekdays: [...draft.weekdays] };
}

function localTime(iso: string) {
  return toDateTimeLocalValue(DateTime.toDate(DateTime.makeUnsafe(iso)));
}

export function scheduleTitle(schedule: ScheduledTaskUpsertSchedule, zone?: string) {
  switch (schedule.type) {
    case "interval":
      return schedule.everyMs % 60_000 === 0
        ? "Every " + schedule.everyMs / 60_000 + " min"
        : "Every " + schedule.everyMs / 1000 + " sec";
    case "once":
      return "Once, " + localTime(schedule.runAt).replace("T", " ") + " local";
    case "webhook":
      return schedule.signature ? "Signed webhook" : "Webhook";
    case "fixed_time": {
      const days =
        schedule.weekdays && schedule.weekdays.length > 0 && schedule.weekdays.length < 7
          ? schedule.weekdays.map((day) => weekdayShortLabel(day, "en")).join(", ")
          : "Daily";
      return days + " at " + schedule.timeOfDay + " " + (zone ?? "server time");
    }
  }
}

export function taskSummary(task: ScheduledTask, zone?: string) {
  return {
    id: task.id,
    updatedAt: task.updatedAt,
    title: task.title,
    enabled: task.enabled,
    schedule: scheduleTitle(task.schedule, zone),
    webhook: task.schedule.type === "webhook",
    projectId: task.projectId,
    threadId: task.threadId,
    status: reportedScheduledRunStatus(task),
    next: task.nextRunAt ? localTime(task.nextRunAt) : null,
    last: task.lastRunAt ? localTime(task.lastRunAt) : null,
    count: task.runCount,
    error: task.lastRunError,
    blocked: task.blockedByPolicy,
  };
}

export function features(config: ServerConfig) {
  const caps = config.environment.capabilities;
  return {
    once: caps.oneTimeSchedules === true,
    modes: caps.scheduledTaskThreadModes === true,
    steer: caps.scheduledTaskSendMode === true,
    gate: caps.scheduledTaskGateScripts === true,
    webhookDenial: managedCapabilityDenial(config.managedPolicy, "webhookTasks"),
  };
}

export function editor(task: ScheduledTask | undefined, now: number) {
  const draft = task ? taskToDraft(task) : EMPTY_TASK_DRAFT;
  return {
    ...editable(draft),
    runAt: draft.runAt || toDateTimeLocalValue(nextLocalHour(now)),
    hasSecret: task?.webhook?.hasSecret === true,
  };
}

const validInput = Schema.is(ScheduledTaskUpsertInput);

export function prepare(
  fields: typeof Fields.Type,
  task: ScheduledTask | undefined,
  caps: ReturnType<typeof features>,
  worktreeBaseRef: string,
  policy?: ServerConfig["managedPolicy"],
) {
  if (!fields.title.trim() || !fields.prompt.trim()) return { error: "Add a title and a prompt." };
  if (fields.scheduleMode === "webhook" && caps.webhookDenial) return { error: caps.webhookDenial };
  if (fields.scheduleMode === "fixed" && !/^([01]?\d|2[0-3]):[0-5]\d$/.test(fields.timeOfDay))
    return { error: "Enter a time such as 09:30." };
  if (fields.threadMode === "new_thread" && fields.threadId)
    return { error: "Clear the destination before starting a new thread each run." };
  const initial = task ? taskToDraft(task) : EMPTY_TASK_DRAFT;
  if (
    (!caps.modes &&
      (fields.threadMode !== initial.threadMode || fields.threadId !== initial.threadId)) ||
    (!caps.steer && fields.sendMode !== initial.sendMode) ||
    (!caps.gate && fields.gateScript !== initial.gateScript)
  )
    return { error: "Update the server to use these task options." };
  const bound = fields.threadId.length > 0;
  const keepCheckout =
    bound && fields.threadId === initial.threadId && fields.projectId === initial.projectId;
  const result = prepareScheduledTask(
    {
      ...initial,
      ...fields,
      // A bound run always uses the thread's checkout. Hidden worktree fields must not block it.
      workspaceMode: keepCheckout ? initial.workspaceMode : bound ? "root" : fields.workspaceMode,
      existingWorktreePath: keepCheckout
        ? initial.existingWorktreePath
        : fields.existingWorktreePath,
      startFromOrigin: keepCheckout ? initial.startFromOrigin : fields.startFromOrigin,
      weekdays: new Set(fields.weekdays),
      filters: fields.filters.map((filter, i) => ({ ...filter, id: String(i) })),
    },
    {
      projectId: fields.projectId,
      selection: fields.modelSelection,
      task,
      liveTask: task,
      worktreeBaseRef: keepCheckout ? initial.baseRef : worktreeBaseRef,
      offersOnce: caps.once || task?.schedule.type === "once",
      offersThreadModes: caps.modes,
      offersGateScripts: caps.gate,
      policy,
    },
  );
  if ("errors" in result)
    return { error: result.errors.map((e) => e.description).join(" ") || "Check the schedule." };
  if (!validInput(result.input))
    return { error: "Check the schedule, workspace and webhook settings." };
  return result;
}
