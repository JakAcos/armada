import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { revertThreadCheckpoint } from "@t3tools/client-runtime/operations";
import {
  runEnvironmentCommand,
  runEnvironmentRpcCommand,
} from "@t3tools/client-runtime/state/runtime";
import {
  findRevertCheckpoint,
  rewindCompletion,
} from "@t3tools/client-runtime/state/thread-checkpoints";
import { rewindFileRestore } from "@t3tools/client-runtime/state/thread-repositories";
import { EnvironmentThreads } from "@t3tools/client-runtime/state/threads";
import {
  CheckpointId,
  CommandId,
  MessageId,
  PROVIDER_SEND_TURN_MAX_ATTACHMENTS,
  RunId,
  ThreadId,
  TrimmedNonEmptyString,
  WS_METHODS,
} from "@t3tools/contracts";
import {
  remapComposerContextAttachments,
  reidentifyComposerContext,
  replaceComposerContextReferences,
  stripAttachmentOnlyBootstrapPrompt,
} from "@t3tools/shared/composerContextReferences";
import * as SecureRandom from "effect/crypto/SecureRandom";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { rewindTargets } from "./checkpoints.ts";
import type { Clients } from "./clients.ts";
import * as Composer from "./composerContext.ts";
import * as Media from "./media.ts";

const Confirmation = Schema.Struct({
  checkpointId: CheckpointId,
  lastRunId: RunId,
  restore: Schema.NullOr(Schema.Literals(["files", "repositories"])),
  worktreePath: Schema.NullOr(TrimmedNonEmptyString),
  localIds: Schema.Array(TrimmedNonEmptyString),
  destinations: Schema.Array(TrimmedNonEmptyString).check(
    Schema.isMaxLength(PROVIDER_SEND_TURN_MAX_ATTACHMENTS),
  ),
});

export const Command = Schema.Struct({
  action: Schema.Literal("rewind"),
  threadId: ThreadId,
  messageId: MessageId,
  confirm: Schema.optionalKey(Confirmation),
});

class RewindError extends Schema.TaggedError<RewindError>()("RewindError", {
  message: Schema.String,
}) {}

const changed = () =>
  new RewindError({ message: "This conversation changed. Select a message to rewind again." });

const prepare = Effect.fn("Armada.rewind.prepare")(function* (
  clients: Clients,
  { threadId, messageId }: typeof Command.Type,
) {
  const { environmentId } = clients;
  const threads = yield* EnvironmentThreads.EnvironmentThreads;
  const changes = threads.changes({ environmentId, threadId });
  const snapshot = yield* Stream.runHead(changes);
  if (
    Option.isNone(snapshot) ||
    snapshot.value.status !== "live" ||
    Option.isNone(snapshot.value.data)
  )
    return yield* changed();
  const data = snapshot.value.data.value;
  const provider = clients.registry
    .get(clients.server.providersValueAtom(environmentId))
    ?.find((p) => p.instanceId === data.thread.modelSelection.instanceId);
  if (!provider || provider.supportsConversationRollback === false)
    return yield* new RewindError({ message: "This provider cannot rewind this conversation." });
  const turnCount = rewindTargets(data, snapshot.value.history).get(messageId);
  const checkpoint = findRevertCheckpoint(data, turnCount);
  const message = data.visibleTurnItems.find(
    ({ item }) => item.type === "user_message" && item.messageId === messageId,
  )?.item;
  const last = data.runs.findLast((run) => run.status !== "rolled_back" && run.status !== "queued");
  if (turnCount === undefined || !checkpoint || message?.type !== "user_message" || !last)
    return yield* changed();
  const { worktreePath } = data.thread;
  const taskFolder =
    checkpoint.status === "missing" && worktreePath
      ? yield* runEnvironmentRpcCommand(environmentId, WS_METHODS.workspaceTaskFolder, {
          worktreePath,
        }).pipe(
          Effect.map((result) => result.taskFolder),
          Effect.orElseSucceed(() => null),
        )
      : null;
  const restore = worktreePath
    ? rewindFileRestore({ projection: data, checkpoint, taskFolder })
    : null;
  const attachments = message.attachments ?? [];
  const preview = {
    checkpointId: checkpoint.id,
    lastRunId: last.id,
    turnCount,
    restore,
    worktreePath,
    files: attachments.map(({ name }) => name),
    text: replaceComposerContextReferences(
      attachments.length ? stripAttachmentOnlyBootstrapPrompt(message.text) : message.text,
      ({ label }) => label,
    ),
  };
  return { changes, data, checkpoint, preview, attachments, message };
});

type Preview = Effect.Success<ReturnType<typeof prepare>>["preview"];

export function accepts(preview: Preview, confirm: typeof Confirmation.Type) {
  return (
    confirm.checkpointId === preview.checkpointId &&
    confirm.lastRunId === preview.lastRunId &&
    confirm.worktreePath === preview.worktreePath &&
    (confirm.restore === null || confirm.restore === preview.restore) &&
    confirm.localIds.length === preview.files.length &&
    new Set(confirm.localIds).size === preview.files.length &&
    confirm.destinations.length === preview.files.length
  );
}

const execute = Effect.fn("Armada.rewind.execute")(function* (
  clients: Clients,
  command: typeof Command.Type,
) {
  const plan = yield* prepare(clients, command);
  const { confirm, threadId } = command;
  if (!confirm) return { preview: plan.preview };
  if (!accepts(plan.preview, confirm)) return yield* changed();
  for (const [index, file] of plan.attachments.entries()) {
    const result = yield* Media.read(clients, {
      action: "attachment",
      attachmentId: file.id,
      fileName: file.name,
      sizeBytes: file.sizeBytes,
      mimeType: file.mimeType,
      destination: confirm.destinations[index]!,
    }).pipe(
      Effect.scoped,
      Effect.orElseSucceed(() => null),
    );
    if (result?.kind !== "saved")
      return yield* new RewindError({
        message: "An attachment could not be recovered. The thread is unchanged.",
      });
  }
  const current = plan.attachments.length ? yield* prepare(clients, command) : plan;
  if (
    !accepts(current.preview, confirm) ||
    current.attachments.some((attachment, idx) => attachment.id !== plan.attachments[idx]?.id)
  )
    return yield* changed();
  const { preview, changes, data, checkpoint } = current;
  const complete = rewindCompletion(data, preview.turnCount);
  if (!complete) return yield* changed();
  const random = yield* SecureRandom.SecureRandom;
  const { message } = current;
  const original = message.context?.records ?? [];
  const ids = yield* Effect.forEach(original, () => random.uuidV4());
  const recovered = reidentifyComposerContext(
    current.attachments.length ? stripAttachmentOnlyBootstrapPrompt(message.text) : message.text,
    original,
    () => ids.pop()!,
  );
  const context = remapComposerContextAttachments(
    recovered.context,
    current.attachments,
    confirm.localIds.map((id) => ({ id })),
  );
  const prompt = Composer.display(recovered.text, context);
  const commandId = CommandId.make(yield* random.uuidV4());
  yield* runEnvironmentCommand(
    clients.environmentId,
    revertThreadCheckpoint({
      commandId,
      threadId,
      turnCount: preview.turnCount,
      checkpointId: checkpoint.id,
      scopeId: checkpoint.scopeId,
      restoreFiles: confirm.restore !== null,
    }).pipe(Effect.provideService(SecureRandom.SecureRandom, random)),
  );
  // The command receipt precedes the provider rollback and any file restores.
  const settled = yield* changes.pipe(
    Stream.map((state) => Option.getOrNull(state.data)),
    Stream.filter(
      (p) => p !== null && (p.thread.rollbackFailure?.requestId === commandId || complete(p)),
    ),
    Stream.runHead,
    Effect.timeout("120 seconds"),
    Effect.orElseSucceed(() => Option.none()),
  );
  if (Option.isNone(settled) || !settled.value)
    return yield* new RewindError({
      message:
        "The rewind is taking longer than expected. Check the conversation before trying again.",
    });
  const { rollbackFailure, rollbackUnrestored } = settled.value.thread;
  if (rollbackFailure?.requestId === commandId)
    return yield* new RewindError({ message: rollbackFailure.message });
  return {
    recovered: prompt.text,
    context: prompt.context,
    unrestored: rollbackUnrestored?.requestId === commandId ? rollbackUnrestored.repositories : [],
  };
});

export const handle = Effect.fn("Armada.rewind.handle")(function* (
  clients: Clients,
  id: number,
  command: typeof Command.Type,
) {
  const reply = yield* execute(clients, command).pipe(
    Effect.catch((error) =>
      Effect.succeed({ error: thrownErrorMessage(error) ?? "Could not rewind the conversation." }),
    ),
  );
  return { type: "rewind", id, ...reply };
});
