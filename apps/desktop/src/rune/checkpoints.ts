import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  buildCheckpointDiffTargets,
  type ThreadHistoryMeta,
} from "@t3tools/client-runtime/state/threads";
import {
  deriveAvailableRevertTurnCounts,
  deriveThreadCheckpointSummaries,
  hasThreadStartCheckpoint,
  rewindTargetResolver,
} from "@t3tools/client-runtime/state/thread-checkpoints";
import { resolveActiveThreadRun } from "@t3tools/client-runtime/state/thread-workflows";
import { turnChanges, turnDiffSections } from "@t3tools/client-runtime/state/thread-repositories";
import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import {
  CHECKPOINT_DIFF_TRUNCATED_MARKER,
  type EnvironmentId,
  type MessageId,
  ORCHESTRATION_V2_WS_METHODS,
  OrchestrationGetTurnDiffInput,
  type OrchestrationV2ThreadProjection,
} from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";

export const Command = Schema.Struct({
  action: Schema.Literal("checkpointDiff"),
  input: OrchestrationGetTurnDiffInput,
});

export function rewindTargets(
  data: OrchestrationV2ThreadProjection,
  history: Pick<ThreadHistoryMeta, "gaps" | "hasMoreHistory">,
) {
  const targets = new Map<MessageId, number>();
  if (resolveActiveThreadRun(data) !== null) return targets;
  const available = deriveAvailableRevertTurnCounts(data);
  if (available.size === 0) return targets;
  const resolve = rewindTargetResolver({
    threadStartCheckpointAvailable: hasThreadStartCheckpoint(data, history.hasMoreHistory),
    historyGaps: history.gaps,
    turnCountByRunId: available,
  });
  for (const row of data.visibleTurnItems) {
    if (row.visibility === "inherited") continue;
    const { item } = row;
    if (
      item.type !== "user_message" &&
      item.type !== "assistant_message" &&
      item.type !== "notification"
    )
      continue;
    const target = resolve(item.runId, item.ordinal);
    if (
      target !== undefined &&
      item.type === "user_message" &&
      (item.inputIntent === "turn_start" || item.inputIntent === "queued_turn")
    )
      targets.set(item.messageId, target);
  }
  return targets;
}

export function checkpointProjection() {
  let prior: OrchestrationV2ThreadProjection | undefined;
  let pages: ThreadHistoryMeta | undefined;
  return (data: OrchestrationV2ThreadProjection, history: ThreadHistoryMeta) => {
    const before = prior;
    const previous = pages;
    prior = data;
    pages = history;
    const same =
      before?.checkpoints === data.checkpoints && before.checkpointScopes === data.checkpointScopes;
    const turns = same
      ? undefined
      : deriveThreadCheckpointSummaries(data)
          .map((summary) => ({
            runId: summary.runId,
            turn: summary.checkpointTurnCount,
            status: summary.status,
            ...turnChanges(summary).totals,
          }))
          .sort((a, b) => a.turn - b.turn);
    const unchanged =
      same &&
      before.runs === data.runs &&
      (resolveActiveThreadRun(data) !== null ||
        (before.visibleTurnItems === data.visibleTurnItems &&
          before.providerThreads === data.providerThreads &&
          before.providerTurns === data.providerTurns &&
          before.attempts === data.attempts &&
          before.contextHandoffs === data.contextHandoffs &&
          before.thread.modelSelection.instanceId === data.thread.modelSelection.instanceId &&
          before.thread.activeProviderThreadId === data.thread.activeProviderThreadId &&
          previous?.hasMoreHistory === history.hasMoreHistory &&
          previous.gaps === history.gaps));
    return {
      turns,
      rewindable: unchanged ? undefined : [...rewindTargets(data, history).keys()],
    };
  };
}

export function section(diff: string) {
  const truncated = diff.endsWith(CHECKPOINT_DIFF_TRUNCATED_MARKER);
  return {
    diff: truncated ? diff.slice(0, -CHECKPOINT_DIFF_TRUNCATED_MARKER.length) : diff,
    truncated,
  };
}

export const read = Effect.fn("Armada.checkpoints.read")(function* (
  environmentId: EnvironmentId,
  id: number,
  input: OrchestrationGetTurnDiffInput,
) {
  const targets = buildCheckpointDiffTargets({
    environmentId,
    ...input,
    ignoreWhitespace: input.ignoreWhitespace ?? false,
  });
  if (!targets.fullThread && !targets.turn) return { type: "checkpointDiff", id, sections: [] };
  const query = Effect.gen(function* () {
    return targets.turn
      ? yield* runEnvironmentRpcCommand(
          environmentId,
          ORCHESTRATION_V2_WS_METHODS.getTurnDiff,
          targets.turn.input,
        )
      : yield* runEnvironmentRpcCommand(
          environmentId,
          ORCHESTRATION_V2_WS_METHODS.getFullThreadDiff,
          targets.fullThread.input,
        );
  });
  return yield* query.pipe(
    Effect.match({
      onSuccess: (response) => ({
        type: "checkpointDiff",
        id,
        sections: turnDiffSections(response, "Thread folder").map(
          ({ name, relativePath, diff }) => ({
            name,
            relativePath,
            ...section(diff),
          }),
        ),
      }),
      onFailure: (error) => ({
        type: "checkpointDiff",
        id,
        error: thrownErrorMessage(error) ?? "Could not read checkpoint changes.",
      }),
    }),
  );
});
