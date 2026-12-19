import { removeInlineContextReference } from "@t3tools/client-runtime/composer-editor/inline-context-references";
import * as Operations from "@t3tools/client-runtime/operations";
import {
  runEnvironmentCommand,
  runEnvironmentRpcCommand,
} from "@t3tools/client-runtime/state/runtime";
import {
  canPromoteQueuedRun,
  deriveThreadQueueWorkflowState,
  queuedRunMoves,
  type QueuedThreadRun,
} from "@t3tools/client-runtime/state/thread-workflows";
import {
  type ChatAttachment,
  ChatAttachmentId,
  getProviderAttachmentLimitError,
  ModelSelection,
  ORCHESTRATION_V2_WS_METHODS,
  type OrchestrationV2ConversationMessage,
  type OrchestrationV2ThreadProjection,
  PROVIDER_SEND_TURN_MAX_ATTACHMENTS,
  PROVIDER_SEND_TURN_MAX_INPUT_CHARS,
  RunId,
  ThreadId,
  TrimmedNonEmptyString,
} from "@t3tools/contracts";
import {
  remapComposerContextAttachments,
  restoreAttachmentOnlyBootstrapPrompt,
  stripAttachmentOnlyBootstrapPrompt,
} from "@t3tools/shared/composerContextReferences";
import * as SecureRandom from "effect/crypto/SecureRandom";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Composer from "./composerContext.ts";
import * as ReferenceChoices from "./referenceChoices.ts";
import * as Attachments from "./attachments.ts";
import type { Clients } from "./clients.ts";
import * as Catalog from "./catalog.ts";

const Edit = Schema.Struct({
  type: Schema.Literal("edit"),
  version: TrimmedNonEmptyString,
  text: Schema.String.check(Schema.isMaxLength(PROVIDER_SEND_TURN_MAX_INPUT_CHARS)),
  context: Schema.optionalKey(Composer.Draft),
  removed: Schema.Array(ChatAttachmentId),
  attachments: Schema.Array(Attachments.Source).check(
    Schema.isMaxLength(PROVIDER_SEND_TURN_MAX_ATTACHMENTS),
  ),
  modelSelection: Schema.optionalKey(ModelSelection),
  cwd: Schema.optionalKey(TrimmedNonEmptyString),
});

export const Command = Schema.Struct({
  action: Schema.Literal("queue"),
  threadId: ThreadId,
  runId: RunId,
  request: Schema.Union([
    Edit,
    Schema.Struct({ type: Schema.Literals(["start", "cancel"]) }),
    Schema.Struct({ type: Schema.Literal("move"), beforeRunId: Schema.NullOr(RunId) }),
    Schema.Struct({ type: Schema.Literal("promote"), targetRunId: RunId }),
  ]),
});

function summary(
  row: QueuedThreadRun,
  workflow: ReturnType<typeof deriveThreadQueueWorkflowState>,
  index: number,
) {
  const { run, message, context, text, attachments } = row;
  const promote = canPromoteQueuedRun(workflow, row);
  return {
    id: run.id,
    version: message && !context?.guest ? DateTime.formatIso(message.updatedAt) : undefined,
    ...Composer.display(
      attachments.length ? stripAttachmentOnlyBootstrapPrompt(text) : text,
      context,
    ),
    attachments,
    modelSelection: message?.followsThreadSelection ? undefined : run.modelSelection,
    moves: queuedRunMoves(workflow.queuedRuns, index).filter(
      (move) => move.beforeRunId !== undefined,
    ),
    canStart: workflow.canSendNow,
    promoteTo: promote ? workflow.activeRun?.id : undefined,
    held: workflow.isHeld,
  };
}

export function queueProjection() {
  let previous: ReturnType<typeof deriveThreadQueueWorkflowState> | undefined;
  return (data: OrchestrationV2ThreadProjection) => {
    if (!data.runs.some((run) => run.status === "queued")) {
      const cleared = previous !== undefined;
      previous = undefined;
      return cleared ? [] : undefined;
    }
    const current = deriveThreadQueueWorkflowState(data);
    const before = previous;
    previous = current;
    if (
      before &&
      before.isHeld === current.isHeld &&
      before.canSendNow === current.canSendNow &&
      before.canPromoteToSteer === current.canPromoteToSteer &&
      before.activeRun?.id === current.activeRun?.id &&
      before.promoteSkipsCompaction === current.promoteSkipsCompaction &&
      before.queuedRuns.length === current.queuedRuns.length &&
      before.queuedRuns.every((row, index) => {
        const next = current.queuedRuns[index];
        return (
          row.run === next?.run &&
          row.message === next.message &&
          row.stopBlocksPromotion === next.stopBlocksPromotion
        );
      })
    )
      return undefined;
    return current.queuedRuns.map((row, index) => summary(row, current, index));
  };
}

class EditError extends Schema.TaggedError<EditError>()("EditError", { message: Schema.String }) {}

const isEditError = Schema.is(EditError);

export function prepareEdit(
  message:
    | Pick<
        OrchestrationV2ConversationMessage,
        "attachments" | "context" | "updatedAt" | "id" | "text"
      >
    | undefined,
  request: typeof Edit.Type,
  added: readonly ChatAttachment[],
) {
  if (
    !message ||
    message.context?.guest ||
    request.version !== DateTime.formatIso(message.updatedAt)
  ) {
    return new EditError({
      message: "This queued message changed or started elsewhere. Your edit is still here.",
    });
  }
  const prompt = Composer.compose(request.text, request.context);
  if (Composer.isInvalid(prompt)) return new EditError({ message: prompt.message });
  let text = prompt.text;
  const context = remapComposerContextAttachments(
    prompt.context ?? message.context,
    request.attachments.map((file) => ({ id: file.localId })),
    added,
  );
  const removed = new Set(request.removed);
  if (request.context && message.context) {
    const initial = Composer.display(message.text, message.context).context?.records ?? [];
    const screenshots = new Set(initial.map(Composer.screenshotId));
    const kept = new Set(
      context?.records.flatMap((record) => ("attachmentId" in record ? [record.attachmentId] : [])),
    );
    for (const record of initial) {
      if (
        "attachmentId" in record &&
        (record.kind === "file" || screenshots.has(record.contextId)) &&
        !kept.has(record.attachmentId)
      )
        removed.add(record.attachmentId);
    }
  }
  const attachments = [...message.attachments.filter((file) => !removed.has(file.id)), ...added];
  const problem = getProviderAttachmentLimitError(attachments);
  if (problem) return new EditError({ message: problem });
  const removedContexts = new Set(
    context?.records.flatMap((record) =>
      "attachmentId" in record && removed.has(record.attachmentId) ? [record.contextId] : [],
    ),
  );
  const records = context?.records
    .filter((record) => {
      if (!removedContexts.has(record.contextId)) return true;
      text = removeInlineContextReference(text, record.contextId).prompt;
      return false;
    })
    .map((record) => {
      if (
        "screenshotContextId" in record &&
        record.screenshotContextId &&
        removedContexts.has(record.screenshotContextId)
      ) {
        const { screenshotContextId: _, ...note } = record;
        return note;
      }
      return record;
    });
  text = restoreAttachmentOnlyBootstrapPrompt(text, attachments.length > 0);
  if (!text.trim()) return new EditError({ message: "Write a message or keep an attachment." });
  return {
    text,
    ...(removed.size === 0 && added.length === 0 && request.context === undefined
      ? {}
      : {
          edit: {
            messageId: message.id,
            attachments,
            ...(context && records ? { context: { ...context, records } } : {}),
          },
        }),
  };
}

const prepare = Effect.fn("Armada.queue.prepare")(function* (
  clients: Clients,
  { threadId, runId, request }: typeof Command.Type,
) {
  const { environmentId } = clients;
  const row = { threadId, runId };
  switch (request.type) {
    case "move":
      return Operations.reorderQueuedRun({ ...row, beforeRunId: request.beforeRunId });
    case "start":
      return Operations.resumeThreadQueue(row);
    case "cancel":
      return Operations.cancelQueuedRun(row);
    case "promote":
      return Operations.promoteQueuedRun({
        threadId,
        queuedRunId: runId,
        targetRunId: request.targetRunId,
      });
    case "edit": {
      const added = request.attachments.length
        ? yield* Attachments.upload(clients, request.attachments)
        : [];
      const data = yield* runEnvironmentRpcCommand(
        environmentId,
        ORCHESTRATION_V2_WS_METHODS.getThreadProjection,
        {
          threadId,
          fields: ["runs", "messages"],
          acceptPrunedOffWindowMessages: true,
        },
      );
      const queued = data.runs.find((run) => run.id === runId && run.status === "queued");
      const message = queued && data.messages.find((item) => item.id === queued.userMessageId);
      const update = prepareEdit(message, request, added);
      if (isEditError(update)) return yield* update;
      if (update.edit?.context)
        yield* ReferenceChoices.check(clients, { text: update.text, context: update.edit.context });
      const providers =
        clients.registry.get(clients.server.providersValueAtom(environmentId)) ?? [];
      return Operations.editQueuedRun({
        ...row,
        ...update,
        ...(request.modelSelection
          ? { modelSelection: Catalog.forSend(providers, request.modelSelection, request.cwd) }
          : {}),
      });
    }
  }
});
export const run = Effect.fn("Armada.queue.run")(function* (
  clients: Clients,
  command: typeof Command.Type,
) {
  const random = yield* SecureRandom.SecureRandom;
  const action = yield* prepare(clients, command);
  yield* runEnvironmentCommand(
    clients.environmentId,
    action.pipe(Effect.provideService(SecureRandom.SecureRandom, random)),
  );
  return {};
}, Effect.scoped);
