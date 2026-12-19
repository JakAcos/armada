import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { scheduledTaskWorktreeBaseRef } from "@t3tools/client-runtime/scheduled-task-worktree";
import { createVcsEnvironmentAtoms } from "@t3tools/client-runtime/state/vcs";
import { webhookAddress } from "@t3tools/client-runtime/webhook-address";
import {
  CommandId,
  IsoDateTime,
  ScheduledTaskId,
  ScheduledTaskWebhookDeliveryId,
  type ScheduledTaskListResult,
} from "@t3tools/contracts";
import * as Clock from "effect/Clock";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";
import { editor, features, Fields, prepare, scheduleTitle, taskSummary } from "./taskDraft.ts";

const Target = Schema.Struct({ id: ScheduledTaskId, updatedAt: IsoDateTime });
const Review = Schema.Struct({
  schedule: Schema.String,
  workspace: Schema.String,
  mode: Schema.String,
});
const Edit = { target: Schema.optionalKey(Target), fields: Fields };
const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("observe") }),
  Schema.Struct({ type: Schema.Literal("edit"), target: Schema.optionalKey(Target) }),
  Schema.Struct({ type: Schema.Literal("review"), ...Edit }),
  Schema.Struct({ type: Schema.Literal("save"), ...Edit, review: Review, commandId: CommandId }),
  Schema.Struct({
    type: Schema.Literals(["delete", "copy", "rotate", "run", "deliveries"]),
    target: Target,
  }),
  Schema.Struct({ type: Schema.Literal("enabled"), target: Target, enabled: Schema.Boolean }),
  Schema.Struct({
    type: Schema.Literal("delivery"),
    target: Target,
    deliveryId: ScheduledTaskWebhookDeliveryId,
  }),
]);
export const Command = Schema.Struct({ action: Schema.Literal("tasks"), request: Request });

function list(result: ScheduledTaskListResult) {
  return {
    timeZone: result.timeZone,
    localZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    rows: result.tasks.map((task) => taskSummary(task, result.timeZone)),
  };
}

const unavailable = "Reconnect to this environment to manage scheduled tasks.";
const stale = "The task changed or was removed. Reopen it to use the latest settings.";

export function make({ environmentId, registry, runtime, server, httpBaseUrl, shells }: Clients) {
  const config = server.configValueAtom(environmentId);
  const shellState = shells.stateValueAtom(environmentId);
  const vcs = createVcsEnvironmentAtoms(runtime);
  const live = server.scheduledTasksLive({ environmentId, input: {} });
  const allowed = server.upsertScheduledTask.permissionAtom(environmentId);
  const rows = Atom.map(live, (result) => AsyncResult.map(result, list));
  const snapshot = Atom.make((get) => {
    const settings = get(config);
    const current = get(rows);
    if (AsyncResult.isFailure(current)) return { error: "Could not load scheduled tasks." };
    if (!settings || !AsyncResult.isSuccess(current)) return null;
    return { data: { ...current.value, writable: get(allowed), ...features(settings) } };
  });

  const perform = Effect.fn("Armada.tasks.perform")(function* (
    request: Exclude<typeof Request.Type, { type: "observe" }>,
  ) {
    if (!registry.get(allowed)) return { error: "This connection cannot manage scheduled tasks." };
    const settings = registry.get(config);
    const current = registry.get(live);
    if (!settings || !AsyncResult.isSuccess(current)) return { error: unavailable };
    const target = request.target;
    const task = target && current.value.tasks.find((t) => t.id === target.id);
    if (target && task?.updatedAt !== target.updatedAt) return { error: stale };
    switch (request.type) {
      case "edit":
        return { draft: editor(task, yield* Clock.currentTimeMillis) };
      case "review":
      case "save": {
        const fields = request.fields;
        const shell = Option.getOrNull(registry.get(shellState).snapshot);
        const project = shell?.projects.find((p) => p.id === fields.projectId);
        if (!project) return { error: "Choose an available project." };
        if (
          fields.threadId &&
          (fields.threadId !== task?.threadId || fields.projectId !== task.projectId) &&
          !shell?.threads.some(
            (t) =>
              t.id === fields.threadId && t.projectId === fields.projectId && t.archivedAt === null,
          )
        )
          return { error: "Choose a conversation in this project." };
        let base = fields.baseRef.trim();
        if (!fields.threadId && !base && fields.workspaceMode === "worktree") {
          const refs = yield* vcs.readRefs.run(registry, {
            environmentId,
            input: { cwd: project.workspaceRoot },
          });
          if (!refs.isRepo)
            return { error: "This project has no Git repository. Choose the project checkout." };
          base = scheduledTaskWorktreeBaseRef("", refs.refs);
        }
        const prepared = prepare(fields, task, features(settings), base, settings.managedPolicy);
        if ("error" in prepared) return prepared;
        const input = prepared.input;
        const strategy = input.workspaceStrategy;
        const workspace = input.threadId
          ? "Thread checkout"
          : strategy.type === "worktree"
            ? "New worktree from " + strategy.baseRef
            : strategy.type === "existing_worktree"
              ? strategy.worktreePath
              : project.workspaceRoot;
        const review = {
          schedule: scheduleTitle(input.schedule, current.value.timeZone),
          workspace,
          mode: input.runtimeMode,
        };
        if (request.type === "review") return { review };
        if (
          review.mode !== request.review.mode ||
          review.workspace !== request.review.workspace ||
          review.schedule !== request.review.schedule
        )
          return { error: "The destination or policy changed. Review this task again." };
        const latest = registry.get(live);
        if (
          target &&
          (!AsyncResult.isSuccess(latest) ||
            !latest.value.tasks.some((t) => t.id === target.id && t.updatedAt === target.updatedAt))
        )
          return { error: stale };
        yield* server.upsertScheduledTask.run(registry, {
          environmentId,
          input: { ...input, commandId: request.commandId },
        });
        return { notice: "Task saved." };
      }
    }
    if (!task) return { error: stale };
    const id = task.id;
    const operation = { environmentId, input: { id } };
    switch (request.type) {
      case "delete":
        yield* server.deleteScheduledTask.run(registry, operation);
        return { notice: "Task deleted." };
      case "enabled":
        yield* server.setScheduledTaskEnabled.run(registry, {
          environmentId,
          input: { id, enabled: request.enabled },
        });
        return { notice: request.enabled ? "Task enabled." : "Task paused." };
      case "run":
        yield* server.runScheduledTaskNow.run(registry, operation);
        return { notice: "Run requested." };
      case "rotate":
        yield* server.rotateScheduledTaskWebhookToken.run(registry, operation);
        return { notice: "URL rotated. Copy the new URL to update your webhook sender." };
      case "copy": {
        if (!task.webhook) return { error: "No webhook address is available." };
        const address = webhookAddress(task.webhook, String(yield* httpBaseUrl));
        if (!address.copyable) return { error: address.note ?? "No webhook URL." };
        return { clipboard: address.address, notice: address.note ?? "Copied webhook URL." };
      }
      case "deliveries": {
        const query = server.scheduledTaskWebhookDeliveries({
          environmentId,
          input: { id, acceptAnyOutcome: true },
        });
        registry.refresh(query);
        return yield* AtomRegistry.getResult(registry, query, { suspendOnWaiting: true });
      }
      case "delivery":
        return yield* AtomRegistry.getResult(
          registry,
          server.scheduledTaskWebhookDelivery({
            environmentId,
            input: { id, deliveryId: request.deliveryId, acceptAnyOutcome: true },
          }),
          { suspendOnWaiting: true },
        );
    }
  });

  return (id: number, request: typeof Request.Type) => {
    if (request.type === "observe")
      return AtomRegistry.toStream(registry, snapshot).pipe(
        Stream.filter((value) => value !== null),
        Stream.map((result) => ({ type: "tasks", id, ...result })),
      );
    return Stream.fromEffect(perform(request)).pipe(
      Stream.map((result) => ({ type: "tasks", id, ...result })),
      Stream.catch((cause) =>
        Stream.make({
          type: "tasks",
          id,
          error: thrownErrorMessage(cause) ?? "The scheduled task request failed.",
        }),
      ),
    );
  };
}
