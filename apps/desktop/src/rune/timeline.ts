import {
  canForkFromRun,
  canForkProjectedAssistantItem,
} from "@t3tools/client-runtime/state/thread-workflows";
import {
  approvalTextParts,
  derivePendingThreadRequests,
} from "@t3tools/client-runtime/state/thread-requests";
import type {
  OrchestrationV2ProjectedTurnItem,
  OrchestrationV2ThreadProjection,
  OrchestrationV2TurnItem,
} from "@t3tools/contracts";

import {
  historyGapSeamsByRow,
  type ThreadHistoryMeta,
} from "@t3tools/client-runtime/state/threads";
import {
  buildProposedPlanMarkdownFilename,
  canCollapseProposedPlan,
  normalizePlanMarkdownForExport,
  proposedPlanPreview,
  proposedPlanTitle,
} from "@t3tools/shared/proposedPlanText";
import { checkpointProjection } from "./checkpoints.ts";
import * as Moves from "./moves.ts";
import * as Peers from "./peers.ts";
import * as PrivateInput from "./privateInput.ts";
import * as Composer from "./composerContext.ts";
import { destinations } from "./fileLinks.ts";
import { queueProjection } from "./queue.ts";

export function approvalText(text: string | undefined) {
  if (text === undefined) return undefined;
  const { parts, tail, hiddenLength } = approvalTextParts(text);
  return [
    ...parts,
    ...(hiddenLength === 0 ? [] : [{ text: "\n[... content omitted ...]\n" }]),
    ...tail,
  ]
    .map((part) => ("named" in part && part.named ? "[" + part.text + "]" : part.text))
    .join("");
}

function requests(data: OrchestrationV2ThreadProjection) {
  const { approvals, userInputs } = derivePendingThreadRequests(data);
  return {
    approvals: approvals.map((request) => ({
      ...request,
      detail: approvalText(request.detail),
      reason: approvalText(request.reason),
      options: request.options?.map((option) => ({
        ...option,
        label: approvalText(option.label),
        warning: approvalText(option.warning),
      })),
    })),
    userInputs,
  };
}

export function content(
  item: OrchestrationV2TurnItem,
  visibility: OrchestrationV2ProjectedTurnItem["visibility"],
) {
  switch (item.type) {
    case "user_message":
    case "assistant_message":
      return {
        messageId: item.messageId,
        ...(item.type === "user_message"
          ? Composer.display(item.text, item.context)
          : { text: item.text, ...(item.streaming ? {} : destinations(item.text)) }),
        ...(item.type === "user_message" && item.freshContext ? { freshContext: true } : {}),
        attachments: item.attachments?.map(({ id, name, mimeType, sizeBytes, type }) => ({
          id,
          name,
          mimeType,
          sizeBytes,
          type,
        })),
      };
    case "reasoning":
      return { text: item.text };
    case "proposed_plan":
      return {
        ...(item.streaming ? {} : destinations(item.markdown)),
        text: item.streaming ? item.markdown : normalizePlanMarkdownForExport(item.markdown),
        plan:
          item.streaming || item.markdown.trim().length === 0
            ? undefined
            : {
                title: proposedPlanTitle(item.markdown),
                fileName: buildProposedPlanMarkdownFilename(item.markdown),
                preview: canCollapseProposedPlan(item.markdown)
                  ? proposedPlanPreview(item.markdown, 10)
                  : undefined,
              },
      };
    case "todo_list":
      return { text: item.explanation ?? "", steps: item.steps };
    case "file_change":
      return {
        text: item.fileName,
        detail: item.diffStr,
        additions: item.additions,
        deletions: item.deletions,
      };
    case "command_execution":
      return { text: item.input, detail: item.output, exitCode: item.exitCode };
    case "file_search":
      return { text: item.pattern ?? "Files" };
    case "web_search":
      return { text: item.patterns?.join(", ") ?? "Web" };
    case "approval_request":
      return {
        text: approvalText(item.prompt) ?? item.requestKind,
        detail: approvalText(item.reason),
      };
    case "user_input_request":
      return { text: item.questions.map((question) => question.question).join("\n") };
    case "notification":
      return { text: item.summary, detail: item.detail };
    case "checkpoint":
      return {
        text: item.files.map((file) => file.path).join(", "),
        checkpointId: item.checkpointId,
      };
    case "error":
      return { text: item.failure.message };
    case "compaction":
    case "handoff":
      return { text: item.summary ?? item.type };
    case "run_interrupt_request":
    case "run_interrupt_result":
    case "system_notice":
      return { text: item.message };
    case "subagent":
      return {
        text: item.prompt,
        detail: item.result ?? item.progress,
        childThreadId: item.childThreadId,
      };
    case "dynamic_tool":
      return {
        text: item.toolName ?? "Tool",
        detail: typeof item.output === "string" ? item.output : undefined,
      };
    case "secret_request":
      return PrivateInput.card(item, visibility);
    case "handoff_request":
      return Moves.card(item, visibility);
    case "link_request":
      return Peers.card(item, visibility);
    default:
      return { text: item.type.replaceAll("_", " ") };
  }
}

function present(
  projectedItem: OrchestrationV2ProjectedTurnItem,
  data: OrchestrationV2ThreadProjection,
) {
  const { item, sourceThreadId, sourceItemId } = projectedItem;
  let forkable = false;
  if (item.type === "assistant_message" && item.runId !== null) {
    const provider = data.providerThreads.find((thread) => thread.id === item.providerThreadId);
    const capabilities = data.providerSessions.find(
      (session) => session.id === provider?.providerSessionId,
    )?.capabilities;
    forkable = canForkProjectedAssistantItem({ projectedItem, capabilities });
  }
  return {
    id: sourceItemId,
    deferred: item.deferredWork?.itemCount,
    sourceThreadId,
    runId: item.runId,
    kind: item.type,
    ...(forkable ? { forkable } : {}),
    status: item.status,
    ...content(item, projectedItem.visibility),
  };
}

// The projection reducer preserves unchanged items. One splice covers streaming, history prepends and rewind.
export function splice<T>(
  before: readonly T[],
  after: readonly T[],
  same: (a: T, b: T) => boolean,
) {
  let start = 0;
  const end = Math.min(before.length, after.length);
  while (start < end && same(before[start]!, after[start]!)) start++;
  let common = 0;
  while (
    common < end - start &&
    same(before[before.length - 1 - common]!, after[after.length - 1 - common]!)
  )
    common++;
  return {
    start,
    remove: before.length - start - common,
    insert: after.slice(start, after.length - common),
  };
}

export function projectItems() {
  let previous: OrchestrationV2ThreadProjection["visibleTurnItems"] | undefined;
  return (data: OrchestrationV2ThreadProjection) => {
    const next = data.visibleTurnItems;
    const patch = splice(
      previous ?? [],
      next,
      (a, b) =>
        a === b ||
        (a.item === b.item &&
          a.sourceThreadId === b.sourceThreadId &&
          a.sourceItemId === b.sourceItemId),
    );
    const reset = previous === undefined;
    previous = next;
    return {
      reset,
      start: patch.start,
      remove: patch.remove,
      insert: patch.insert.map((item) => present(item, data)),
    };
  };
}

export function timeline() {
  const queue = queueProjection();
  const checkpoints = checkpointProjection();
  const items = projectItems();
  return (data: OrchestrationV2ThreadProjection, history: ThreadHistoryMeta) => {
    const next = data.visibleTurnItems;
    return {
      ...items(data),
      gaps: history.gaps?.length
        ? Object.fromEntries(
            [
              ...historyGapSeamsByRow(
                history.gaps,
                next.map((row) => ({ id: row.sourceItemId, ordinal: row.item.ordinal })),
                (row) => row.ordinal,
              ),
            ].map(([key, seams]) => [key ?? "", seams]),
          )
        : {},
      ...requests(data),
      pendingForkRuns: data.runs.filter((run) => !canForkFromRun(run)).map((run) => run.id),
      queued: queue(data),
      ...checkpoints(data, history),
    };
  };
}
