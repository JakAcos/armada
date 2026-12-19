import {
  feedbackCardPreview,
  feedbackConversationHint,
  feedbackPreviewFields,
  feedbackRequestDisplay,
  feedbackTraceLines,
  feedbackTraceSummary,
  type FeedbackRequestItem,
} from "@t3tools/client-runtime/feedback-request";
import type { AgentFeedbackTrace, OrchestrationV2ProjectedTurnItem } from "@t3tools/contracts";

function outline(trace: AgentFeedbackTrace) {
  return {
    summary: feedbackTraceSummary(trace),
    lines: feedbackTraceLines(trace).map(({ line, text }) =>
      text === undefined ? line : line + "\n" + text,
    ),
  };
}

export function reportCard(
  item: Pick<FeedbackRequestItem, "feedbackStatus" | "preview" | "conversationTrace">,
  visibility: OrchestrationV2ProjectedTurnItem["visibility"],
) {
  const display = feedbackRequestDisplay(item, visibility);
  const preview = feedbackCardPreview(item, false);
  const full = feedbackCardPreview(item, true).trace;
  const trace = preview.trace;
  return {
    text: preview.subject,
    status: display.kind === "pending" ? "Awaiting review" : display.label,
    report: {
      pending: display.kind === "pending",
      fields: feedbackPreviewFields(preview),
      outline: trace
        ? outline({
            ...trace,
            textTurns: 0,
            entries: trace.entries.map(({ text: _, ...entry }) => entry),
          })
        : undefined,
      conversation: full?.entries.some((entry) => entry.text !== undefined)
        ? { ...outline(full), hint: feedbackConversationHint(full) }
        : undefined,
    },
  };
}
