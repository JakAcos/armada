import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { readWorkflowQuestion } from "@t3tools/client-runtime/workflows";
import {
  WorkflowAnswerInput,
  WorkflowRunGetInput,
  WorkflowRunResumeInput,
  WorkflowRunCancelInput,
  WorkflowDefinitionSaveInput,
  WorkflowDefinitionDeleteInput,
  type WorkflowDefinitionFiles,
  type WorkflowRunDetail,
  type WorkflowRunsSnapshot,
} from "@t3tools/contracts";
import { MAX_WORKFLOW_SKIPPED_RUNS_KEPT } from "@t3tools/contracts/settings";
import * as Clock from "effect/Clock";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";
import { questions, runView, summary } from "./workflowView.ts";

const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("observe") }),
  Schema.Struct({ type: Schema.Literal("run"), input: WorkflowRunGetInput }),
  Schema.Struct({ type: Schema.Literal("files"), name: Schema.optionalKey(Schema.String) }),
  Schema.Struct({ type: Schema.Literal("enabled"), enabled: Schema.Boolean }),
  Schema.Struct({
    type: Schema.Literal("keep"),
    count: Schema.Int.check(
      Schema.isBetween({ minimum: 0, maximum: MAX_WORKFLOW_SKIPPED_RUNS_KEPT }),
    ),
    previous: Schema.Int,
  }),
  Schema.Struct({
    type: Schema.Literal("answer"),
    input: WorkflowAnswerInput,
    askedAt: Schema.String,
  }),
  Schema.Struct({
    type: Schema.Literal("resume"),
    input: WorkflowRunResumeInput,
    updatedAt: Schema.String,
  }),
  Schema.Struct({
    type: Schema.Literal("cancel"),
    input: WorkflowRunCancelInput,
    updatedAt: Schema.String,
  }),
  Schema.Struct({
    type: Schema.Literal("save"),
    input: WorkflowDefinitionSaveInput,
    baseline: Schema.NullOr(Schema.String),
  }),
  Schema.Struct({
    type: Schema.Literal("remove"),
    input: WorkflowDefinitionDeleteInput,
    baseline: Schema.String,
  }),
]);
export const Command = Schema.Struct({ action: Schema.Literal("workflows"), request: Request });
type Mutation = Exclude<typeof Request.Type, { type: "observe" | "run" | "files" }>;
const unavailable = "Reconnect to this server and reopen Workflows.";
const changed = "The run changed. Review the current run before continuing.";

export function runProblem(
  snapshot: WorkflowRunsSnapshot,
  detail: WorkflowRunDetail,
  request: Extract<Mutation, { type: "answer" | "resume" | "cancel" }>,
) {
  const id = request.input.runId;
  if (detail.run.runId !== id) return changed;
  const run = snapshot.runs.find((r) => r.runId === id) ?? detail.run;
  if (run.endedAt !== null) return changed;
  if (request.type === "answer") {
    const q = questions(snapshot, detail).find(
      (q) => q.name === request.input.name && q.askedAt === request.askedAt,
    );
    const choice =
      q && readWorkflowQuestion(q).choices.find((option) => option.value === request.input.choice);
    if (!choice) return "This question changed or was already answered.";
    if (choice.requireReason && !request.input.reason?.trim())
      return "Give a reason for this answer.";
  } else if (
    run.updatedAt !== request.updatedAt ||
    (request.type === "resume" && (run.status !== "paused" || run.retired))
  )
    return changed;
  return null;
}

export function fileProblem(
  current: WorkflowDefinitionFiles,
  request: Extract<Mutation, { type: "remove" | "save" }>,
) {
  const file = current.files.find((file) => file.name === request.input.name);
  if (current.single && (!file || request.type === "remove"))
    return "This server uses one workflow file.";
  if ((file?.source ?? null) !== request.baseline)
    return "The file changed on disk. Review its latest contents before saving or deleting.";
  return null;
}

export function make({ registry, server, environmentId }: Clients) {
  const config = server.configValueAtom(environmentId);
  const live = server.workflowsLive({ environmentId, input: {} });
  const definitions = server.workflowDefinition({ environmentId, input: {} });
  const selected = (runId: string) => server.workflowRun({ environmentId, input: { runId } });
  const list = Atom.map(live, (result) => AsyncResult.map(result, summary));
  const settings = server.updateSettings.permissionAtom(environmentId);
  const answer = server.answerWorkflowQuestion.permissionAtom(environmentId);
  const resume = server.resumeWorkflowRun.permissionAtom(environmentId);
  const cancel = server.cancelWorkflowRun.permissionAtom(environmentId);
  const save = server.saveWorkflowDefinition.permissionAtom(environmentId);
  const remove = server.deleteWorkflowDefinition.permissionAtom(environmentId);
  const snapshot = Atom.make((get) => {
    const options = get(config)?.settings;
    if (!options) return null;
    const access = {
      enabled: options.workflowsEnabled,
      kept: options.workflowSkippedRunsKept,
      configure: get(settings),
      answer: get(answer),
      resume: get(resume),
      cancel: get(cancel),
      save: get(save),
      remove: get(remove),
    };
    if (!access.enabled) return { access };
    const data = get(list);
    if (AsyncResult.isFailure(data)) return { access, error: "Could not load workflow runs." };
    return AsyncResult.isSuccess(data) ? { access, list: data.value } : { access };
  });

  const perform = Effect.fn("Armada.workflows.perform")(function* (request: Mutation) {
    const options = registry.get(config)?.settings;
    if (!options) return { error: unavailable };
    if (request.type === "enabled" || request.type === "keep") {
      if (
        request.type === "keep" &&
        (!options.workflowsEnabled || request.previous !== options.workflowSkippedRunsKept)
      )
        return { error: "Retention settings changed. Review the new limit." };
      const patch =
        request.type === "enabled"
          ? { workflowsEnabled: request.enabled }
          : { workflowSkippedRunsKept: request.count };
      yield* server.updateSettings.run(registry, { environmentId, input: { patch } });
      return { ok: true };
    }
    if (!options.workflowsEnabled) return { error: "Workflows are off on this server." };
    if (request.type === "save" || request.type === "remove") {
      const current = registry.get(definitions);
      if (!AsyncResult.isSuccess(current) || current.waiting)
        return { error: "Wait for the latest workflow files." };
      const error = fileProblem(current.value, request);
      if (error) return { error };
      const result =
        request.type === "save"
          ? yield* server.saveWorkflowDefinition.run(registry, {
              environmentId,
              input: request.input,
            })
          : yield* server.deleteWorkflowDefinition.run(registry, {
              environmentId,
              input: request.input,
            });
      registry.refresh(definitions);
      return { write: result };
    }
    const rows = registry.get(live);
    const current = registry.get(selected(request.input.runId));
    if (!AsyncResult.isSuccess(current) || !AsyncResult.isSuccess(rows))
      return { error: unavailable };
    const error = runProblem(rows.value, current.value, request);
    if (error) return { error };
    switch (request.type) {
      case "answer":
        yield* server.answerWorkflowQuestion.run(registry, { environmentId, input: request.input });
        break;
      case "resume":
        yield* server.resumeWorkflowRun.run(registry, { environmentId, input: request.input });
        break;
      case "cancel":
        yield* server.cancelWorkflowRun.run(registry, { environmentId, input: request.input });
        break;
    }
    return { ok: true };
  });

  const observe = (request: typeof Request.Type) => {
    if (request.type === "observe") return AtomRegistry.toStream(registry, snapshot);
    if (request.type === "files")
      return AtomRegistry.toStream(
        registry,
        Atom.make((get) => {
          if (!get(config)?.settings.workflowsEnabled)
            return { error: "Workflows are off on this server." };
          const current = get(definitions);
          if (AsyncResult.isFailure(current)) return { error: "Could not read workflow files." };
          if (!AsyncResult.isSuccess(current)) return null;
          const { files, ...state } = current.value;
          return {
            files: {
              ...state,
              files: files.map(({ source, ...file }) => ({
                ...file,
                source: request.name === file.name ? source : undefined,
              })),
            },
          };
        }),
      );
    if (request.type === "run") {
      const query = selected(request.input.runId);
      const detail = Atom.make((get) => {
        if (!get(config)?.settings.workflowsEnabled)
          return { error: "Workflows are off on this server." };
        const rows = get(live);
        const current = get(query);
        if (AsyncResult.isFailure(rows) || AsyncResult.isFailure(current))
          return { error: "Could not read this run." };
        if (!AsyncResult.isSuccess(current) || !AsyncResult.isSuccess(rows)) return null;
        return { snapshot: rows.value, run: current.value };
      });
      return AtomRegistry.toStream(registry, detail).pipe(
        Stream.mapEffect(
          Effect.fn("Armada.workflows.detail")(function* (row) {
            if (!row || "error" in row) return row;
            return { detail: runView(row.snapshot, row.run, yield* Clock.currentTimeMillis) };
          }),
        ),
      );
    }
    return Stream.fromEffect(perform(request)).pipe(
      Stream.catch((cause) =>
        Stream.make({ error: thrownErrorMessage(cause) ?? "Could not update this workflow." }),
      ),
    );
  };
  return (id: number, request: typeof Request.Type) => {
    const stream: Stream.Stream<object | null> = observe(request);
    return stream.pipe(
      Stream.filter((event) => event !== null),
      Stream.map((event) => ({ type: "workflows", id, ...event })),
    );
  };
}
