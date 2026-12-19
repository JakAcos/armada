import type { ThreadStructure } from "./models.ts";
import type { ThreadHistoryGapSeam } from "./threadHistoryMerge.ts";
import {
  findProviderHandoffAtRewindBoundary,
  type OrchestrationV2ProviderTurn,
  type RunAttemptId,
} from "@t3tools/contracts";
import type {
  CheckpointId,
  CheckpointRef,
  CheckpointScopeId,
  MessageId,
  OrchestrationV2CheckpointFileTotals,
  OrchestrationV2ThreadProjection,
  RunId,
} from "@t3tools/contracts";
import * as DateTime from "effect/DateTime";

import {
  repositoryCheckpointScopeIds,
  deriveTurnRepositoryChanges,
  type TurnRepositoryChanges,
} from "./threadRepositories.ts";

export function findRevertCheckpoint(
  projection:
    | Pick<OrchestrationV2ThreadProjection, "checkpoints" | "checkpointScopes">
    | null
    | undefined,
  turnCount: number | undefined,
) {
  if (projection == null || turnCount === undefined) return undefined;
  const repositories = repositoryCheckpointScopeIds(projection.checkpointScopes);
  return projection.checkpoints.findLast(
    (checkpoint) =>
      !repositories.has(checkpoint.scopeId) &&
      checkpoint.status !== "stale" &&
      (checkpoint.appRunOrdinal === turnCount ||
        (checkpoint.appRunOrdinal === null &&
          checkpoint.ordinalWithinScope === turnCount &&
          (turnCount === 0 || checkpoint.conversationOnly === true))),
  );
}

export interface ThreadCheckpointSummary {
  readonly checkpointId?: CheckpointId;
  readonly scopeId?: CheckpointScopeId;
  readonly runId: RunId;
  readonly checkpointTurnCount: number;
  readonly checkpointRef: CheckpointRef;
  readonly status: "ready" | "missing" | "error" | "stale";
  /** A prefix of the changed files when `filesTotal` is set; see `changedFileTotals`. */
  readonly files: ReadonlyArray<{
    readonly path: string;
    readonly kind: string;
    readonly additions: number;
    readonly deletions: number;
  }>;
  readonly filesTotal?: OrchestrationV2CheckpointFileTotals;
  /**
   * Tracked repositories this turn changed, by name; set only when there are any. `files` above
   * stays the thread folder's own, so a turn can have repositories while `status` is `missing`.
   */
  readonly repositories?: ReadonlyArray<TurnRepositoryChanges>;
  readonly assistantMessageId: MessageId | null;
  readonly completedAt: string;
}

export function deriveThreadCheckpointSummaries(
  projection: Pick<OrchestrationV2ThreadProjection, "checkpoints" | "messages"> &
    Partial<Pick<OrchestrationV2ThreadProjection, "checkpointScopes">>,
): ReadonlyArray<ThreadCheckpointSummary> {
  const repositoriesByRun =
    projection.checkpointScopes === undefined
      ? undefined
      : deriveTurnRepositoryChanges({
          checkpoints: projection.checkpoints,
          checkpointScopes: projection.checkpointScopes,
        });
  let assistantMessageIdsByRun: Map<RunId, MessageId | null | undefined> | undefined;
  let nextMessageIndex = -1;
  return projection.checkpoints.flatMap((checkpoint) => {
    // A revert keeps the checkpoints of the turns it discarded, marked stale.
    if (
      checkpoint.appRunOrdinal === null ||
      checkpoint.runId === null ||
      checkpoint.status === "stale"
    )
      return [];
    const messages = projection.messages;
    if (assistantMessageIdsByRun === undefined) {
      assistantMessageIdsByRun = new Map();
      for (const entry of projection.checkpoints) {
        if (entry.appRunOrdinal !== null && entry.runId !== null) {
          assistantMessageIdsByRun.set(entry.runId, undefined);
        }
      }
      nextMessageIndex = messages.length - 1;
    }
    // Resume the reverse scan only as far as this checkpoint needs. Recent
    // checkpoints must not force a traversal of unrelated older history.
    while (nextMessageIndex >= 0 && assistantMessageIdsByRun.get(checkpoint.runId) === undefined) {
      const message = messages[nextMessageIndex--]!;
      const { runId, role } = message;
      if (
        role === "assistant" &&
        runId !== null &&
        assistantMessageIdsByRun.has(runId) &&
        assistantMessageIdsByRun.get(runId) === undefined
      ) {
        assistantMessageIdsByRun.set(runId, message.id ?? null);
      }
    }
    const assistantMessageId = assistantMessageIdsByRun.get(checkpoint.runId) ?? null;
    const repositories = repositoriesByRun?.get(checkpoint.runId);
    return [
      {
        checkpointId: checkpoint.id,
        scopeId: checkpoint.scopeId,
        runId: checkpoint.runId,
        checkpointTurnCount: checkpoint.appRunOrdinal,
        checkpointRef: checkpoint.ref,
        status: checkpoint.status,
        files: checkpoint.files,
        ...(checkpoint.filesTotal === undefined ? {} : { filesTotal: checkpoint.filesTotal }),
        ...(repositories === undefined ? {} : { repositories }),
        assistantMessageId,
        completedAt: DateTime.formatIso(checkpoint.capturedAt),
      },
    ];
  });
}

export function hasThreadStartCheckpoint(
  projection: ThreadStructure | null,
  hasMoreHistory: boolean,
) {
  if (!projection || !findRevertCheckpoint(projection, 0)) return false;
  // The current fork's marker separates the paged parent prefix from all local runs.
  return (
    !hasMoreHistory ||
    projection.visibleTurnItems.some(
      (row) =>
        row.visibility === "synthetic" &&
        row.item.type === "fork" &&
        row.item.targetThreadId === projection.thread.id,
    )
  );
}

/** A visible predecessor pins a rewind through its provider turn or the first destination handoff. */
export function deriveAvailableRevertTurnCounts(projection: ThreadStructure | null) {
  const available = new Map<RunId | null, number>();
  const providerThread = projection?.providerThreads.find(
    (candidate) => candidate.id === projection.thread.activeProviderThreadId,
  );
  if (
    !providerThread?.providerSessionId ||
    providerThread.providerInstanceId !== projection?.thread.modelSelection.instanceId
  )
    return available;
  available.set(null, 0);
  const captured = new Set(
    projection.checkpoints.flatMap((checkpoint) =>
      checkpoint.runId !== null &&
      checkpoint.appRunOrdinal !== null &&
      checkpoint.status !== "stale"
        ? [checkpoint.runId]
        : [],
    ),
  );
  const attemptsById = new Map(projection.attempts.map((attempt) => [attempt.id, attempt]));
  const providerTurnsById = new Map<
    OrchestrationV2ProviderTurn["id"],
    OrchestrationV2ProviderTurn
  >();
  const latestTurnByAttempt = new Map<RunAttemptId, OrchestrationV2ProviderTurn>();
  for (const turn of projection.providerTurns) {
    providerTurnsById.set(turn.id, turn);
    if (turn.runAttemptId === null) continue;
    const latest = latestTurnByAttempt.get(turn.runAttemptId);
    if (latest === undefined || turn.ordinal > latest.ordinal) {
      latestTurnByAttempt.set(turn.runAttemptId, turn);
    }
  }
  for (const run of projection.runs) {
    if (
      providerThread.firstRunOrdinal === run.ordinal + 1 &&
      findProviderHandoffAtRewindBoundary(providerThread, run, projection.contextHandoffs)?.delivery
        ?.status === "inline" &&
      findRevertCheckpoint(projection, run.ordinal)?.conversationOnly
    ) {
      available.set(run.id, run.ordinal);
    }
    if (run.activeAttemptId === null || !captured.has(run.id)) continue;
    const attempt = attemptsById.get(run.activeAttemptId);
    const providerTurn =
      latestTurnByAttempt.get(run.activeAttemptId) ??
      (attempt?.providerTurnId == null ? undefined : providerTurnsById.get(attempt.providerTurnId));
    // A ready file checkpoint alone cannot restore the provider conversation.
    if (providerTurn?.providerThreadId === providerThread.id) available.set(run.id, run.ordinal);
  }
  return available;
}

export function rewindCompletion(initial: ThreadStructure, turnCount: number) {
  const providerThreadId = initial.thread.activeProviderThreadId;
  const initialProviderThread = initial.providerThreads.find(
    (providerThread) => providerThread.id === providerThreadId,
  );
  const initialProviderThreadIds = new Set(initial.providerThreads.map((thread) => thread.id));
  // Paging can omit the source run. Rollback commits the entire settled suffix atomically.
  const witness = initial.runs.reduce<(typeof initial.runs)[number] | undefined>((latest, run) => {
    if (
      run.ordinal <= turnCount ||
      (run.status !== "completed" &&
        run.status !== "interrupted" &&
        run.status !== "failed" &&
        run.status !== "cancelled")
    )
      return latest;
    return latest === undefined || run.ordinal > latest.ordinal ? run : latest;
  }, undefined);
  if (witness === undefined) return undefined;
  return (thread: ThreadStructure) =>
    thread.providerThreads.some(
      (providerThread) =>
        (providerThread.id === providerThreadId ||
          // Claude resets to a fresh root session when rewinding to thread start.
          ((turnCount === 0 || initialProviderThread?.firstRunOrdinal === turnCount + 1) &&
            providerThread.ownerNodeId === null &&
            providerThread.appThreadId === initial.thread.id &&
            providerThread.providerInstanceId === initialProviderThread?.providerInstanceId &&
            !initialProviderThreadIds.has(providerThread.id))) &&
        providerThread.lastRunOrdinal === (turnCount === 0 ? null : turnCount),
    ) && thread.runs.some((run) => run.id === witness.id && run.status === "rolled_back");
}

// Run ordinals keep increasing after a rewind. A history gap breaks the predecessor chain.
export function rewindTargetResolver(input: {
  readonly historyGaps?: ReadonlyArray<ThreadHistoryGapSeam> | undefined;
  readonly threadStartCheckpointAvailable: boolean;
  readonly turnCountByRunId: ReadonlyMap<RunId | null, number>;
}) {
  const targetByRunId = new Map<RunId, number | undefined>();
  const historyGaps = input.historyGaps ?? [];
  let nextGap = 0;
  let previousRunId: RunId | null = null;
  return (runId: RunId | null | undefined, ordinal: number | undefined) => {
    if (
      ordinal !== undefined &&
      nextGap < historyGaps.length &&
      ordinal >= historyGaps[nextGap]!.ordinal
    ) {
      while (nextGap < historyGaps.length && ordinal >= historyGaps[nextGap]!.ordinal) nextGap += 1;
      previousRunId = null;
      targetByRunId.clear();
    }
    if (runId == null) return undefined;
    if (!targetByRunId.has(runId)) {
      targetByRunId.set(
        runId,
        previousRunId === null
          ? nextGap === 0 && input.threadStartCheckpointAvailable
            ? 0
            : undefined
          : input.turnCountByRunId.get(previousRunId),
      );
      previousRunId = runId;
    }
    return targetByRunId.get(runId);
  };
}
