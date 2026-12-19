import {
  buildWorkflowTimeline,
  groupWorkflowRuns,
  listedWorkflowRuns,
  readWorkflowQuestion,
  withWorkflowRun,
  workflowAnswer,
  workflowReferenceLabel,
  workflowReferenceThreadId,
  workflowResultLines,
  workflowRunChildren,
  workflowRunLists,
  workflowRunNow,
  workflowRunState,
  type WorkflowBeat,
} from "@t3tools/client-runtime/workflows";
import {
  workflowInboxQueue,
  workflowInboxRows,
  workflowInboxRunRows,
} from "@t3tools/client-runtime/workflow-inbox";
import {
  type WorkflowQuestion,
  type WorkflowRun,
  type WorkflowRunDetail,
  type WorkflowRunsSnapshot,
  type WorkflowStep,
  workflowQuestionKey,
} from "@t3tools/contracts";
import * as DateTime from "effect/DateTime";
import { parseUrl } from "@t3tools/shared/url";

import { threadUrl } from "./links.ts";

function threadRef(thread: WorkflowQuestion["thread"]) {
  return thread
    ? {
        threadId: thread.threadId,
        url: thread.environmentId ? threadUrl(thread.environmentId, thread.threadId) : undefined,
      }
    : null;
}

const heading = (run: WorkflowRun) => ({
  runId: run.runId,
  workflow: run.workflow,
  title: run.title || run.workflow,
  status: run.status,
  updatedAt: run.updatedAt,
  tags: run.tags ?? [],
});

const ask = (question: WorkflowQuestion) => ({
  key: workflowQuestionKey(question),
  runId: question.runId,
  name: question.name,
  askedAt: question.askedAt,
  kind: question.kind,
  thread: threadRef(question.thread),
  ...readWorkflowQuestion(question),
});

export function summary(snapshot: WorkflowRunsSnapshot) {
  const { runs, skipped } = listedWorkflowRuns(snapshot.runs, true);
  const groups = groupWorkflowRuns(snapshot.workflows, runs, snapshot.questions);
  const roots = workflowRunLists(groups).all;
  const inbox = workflowInboxQueue(workflowInboxRows(snapshot), [], {
    text: "",
    kind: null,
    sort: "oldest",
  });
  const items = workflowInboxRunRows(roots);
  return {
    runs: roots.map((node, index) => ({
      ...heading(node.run),
      ...workflowRunState(node),
      now: workflowRunNow(node),
      ask: items[index]?.ask?.view.title,
    })),
    questions: inbox.flatMap(({ ask: item, run }) =>
      item
        ? [
            {
              key: item.key,
              runId: item.question.runId,
              title: item.view.title,
              askedAt: item.question.askedAt,
              kind: item.kind,
              workflow: run?.workflow ?? "",
              context: run?.title ?? "",
              tags: run?.tags ?? [],
            },
          ]
        : [],
    ),
    skipped,
    unlisted: snapshot.unlisted,
    definitions: snapshot.workflows,
    problem: snapshot.definition?.problem,
  };
}

const resultLines = (result: WorkflowRun["result"]) =>
  workflowResultLines(result).map(({ label, value }) => (label ? label + " = " + value : value));

function step(item: WorkflowBeat | WorkflowStep) {
  const thread =
    "thread" in item
      ? item.thread
      : item.threadId
        ? { threadId: item.threadId, environmentId: item.environmentId }
        : null;
  const answer = item.kind === "ask" ? workflowAnswer(item.result) : null;
  return {
    name: item.name,
    kind: item.kind,
    status: item.status,
    detail: item.detail,
    attempts: item.attempts,
    ahead: item.ahead,
    thread: threadRef(thread),
    parallel: "parallel" in item && item.parallel,
    child: "childRun" in item && item.childRun ? heading(item.childRun) : undefined,
    lines: answer
      ? [answer.choice, answer.reason, answer.answeredBy, answer.answeredAt].filter(
          (s) => s !== null,
        )
      : resultLines(item.result),
    said: item.said,
    startedAt:
      "startedAt" in item
        ? item.startedAt
        : Number.isFinite(item.startMs)
          ? DateTime.formatIso(DateTime.makeUnsafe(item.startMs))
          : "",
  };
}

export function questions(snapshot: WorkflowRunsSnapshot, detail: WorkflowRunDetail) {
  const id = detail.run.runId;
  return withWorkflowRun(snapshot, detail).questions.filter((q) => q.runId === id);
}

export function runView(snapshot: WorkflowRunsSnapshot, detail: WorkflowRunDetail, nowMs: number) {
  const run = snapshot.runs.find((r) => r.runId === detail.run.runId) ?? detail.run;
  const children = workflowRunChildren(
    {
      run,
      questions: [],
      children: snapshot.runs
        .filter((child) => child.parentRunId === run.runId)
        .map((run) => ({ run, questions: [], children: [] })),
    },
    detail,
  );
  const timeline = buildWorkflowTimeline({ run, steps: detail.steps, children, nowMs });
  const references = [...(run.subject ? [run.subject] : []), ...detail.references];
  const unique = new Map(references.map((r) => [r.kind + ":" + r.key, r]));
  return {
    ...heading(run),
    parent: run.parentRunId,
    retired: run.retired,
    ended: run.endedAt !== null,
    detail: run.detail,
    startedAt: run.startedAt,
    resumesAt: run.resumesAt,
    lines: resultLines(detail.run.result),
    children: children.map(heading),
    questions: questions(snapshot, detail).map(ask),
    steps: timeline.rows.flatMap((row) =>
      row.kind === "quick" ? row.steps.map(step) : [step(row)],
    ),
    references: Array.from(unique.values(), (ref) => {
      const url = ref.url ? parseUrl(ref.url) : undefined;
      return {
        label: workflowReferenceLabel(ref),
        title: ref.title,
        kind: ref.kind,
        threadId: workflowReferenceThreadId(ref),
        url:
          url && ["http:", "https:"].includes(url.protocol) && !url.username && !url.password
            ? url.href
            : null,
      };
    }),
  };
}
