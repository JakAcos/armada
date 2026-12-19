import type {
  WorkflowDefinitionFiles,
  WorkflowRunDetail,
  WorkflowRunsSnapshot,
} from "@t3tools/contracts";
import { it, expect } from "vite-plus/test";
import { runView, summary } from "./workflowView.ts";
import { fileProblem, runProblem } from "./workflows.ts";

import { initializeGT } from "gt-i18n";

await initializeGT({ defaultLocale: "en" });

const time = "2026-12-19T12:00:00Z";
const run = {
  runId: "batch",
  status: "waiting",
  title: "Check notes",
  workflow: "check",
  version: 1,
  detail: null,
  result: null,
  pauses: 0,
  retired: false,
  resumesAt: null,
  parentRunId: null,
  parentStep: null,
  startedAt: time,
  updatedAt: time,
  endedAt: null,
} as const;
const question = {
  runId: "review",
  name: "continue",
  askedAt: time,
  thread: null,
  request: {
    title: "Ready?",
    choices: ["Post", "Wait"],
    choiceDetails: [{ value: "Wait", requireReason: true }],
  },
};
const child = { ...run, runId: "review", parentRunId: run.runId, parentStep: "approve" };
const detail: WorkflowRunDetail = { run: child, steps: [], questions: [question], references: [] };
const snapshot: WorkflowRunsSnapshot = { runs: [run, child], workflows: [], questions: [question] };

it("keeps a child question on the child even when the work is grouped under its parent", () => {
  const list = summary(snapshot);
  expect(list.runs.map((r) => [r.runId, r.ask])).toEqual([["batch", "Ready?"]]);
  expect(list.questions.map((q) => q.runId)).toEqual(["review"]);
  const view = runView(
    snapshot,
    {
      ...detail,
      run,
      steps: [
        {
          name: "approve",
          kind: "wait",
          status: "running",
          attempts: 1,
          detail: null,
          threadId: null,
          environmentId: null,
          result: null,
          said: null,
          startedAt: time,
          endedAt: null,
        },
      ],
      references: [
        {
          key: "a",
          kind: "url",
          title: "Unsafe",
          url: "file:///tmp/example",
          origin: "step",
          state: null,
          steps: [],
          address: null,
        },
        {
          key: "b",
          kind: "thread",
          title: "Discuss",
          url: null,
          origin: "step",
          state: null,
          steps: [],
          address: { threadId: "notes" },
        },
      ],
    },
    Date.parse(time),
  );
  expect(view.steps[0]?.child?.runId).toBe("review");
  expect(view.questions).toEqual([]);
  expect(view.references.map((r) => [r.url, r.threadId])).toEqual([
    [null, null],
    [null, "notes"],
  ]);
});

it("refuses stale answers and retired resumes while allowing an older unlisted run to be answered", () => {
  const input = { runId: "review", name: "continue", choice: "Wait", reason: "Update the notes" };
  const answer = { type: "answer", input, askedAt: time } as const;
  expect(runProblem(snapshot, detail, answer)).toBeNull();
  expect(runProblem({ ...snapshot, runs: [], questions: [] }, detail, answer)).toBeNull();
  expect(runProblem({ ...snapshot, questions: [] }, detail, answer)).toMatch(/already answered/);
  expect(runProblem(snapshot, detail, { ...answer, askedAt: "earlier" })).toMatch(/changed/);
  expect(runProblem(snapshot, detail, { ...answer, input: { ...input, reason: " " } })).toMatch(
    /reason/,
  );
  expect(
    runProblem(snapshot, detail, { ...answer, input: { ...input, choice: "Something else" } }),
  ).toMatch(/changed/);
  const resume = { type: "resume", input: { runId: "review" }, updatedAt: time } as const;
  const paused = { ...child, status: "paused" } as const;
  expect(runProblem({ ...snapshot, runs: [paused] }, detail, resume)).toBeNull();
  expect(runProblem({ ...snapshot, runs: [{ ...paused, retired: true }] }, detail, resume)).toMatch(
    /changed/,
  );
  expect(runProblem(snapshot, detail, { ...resume, type: "cancel", updatedAt: "earlier" })).toMatch(
    /changed/,
  );
});

it("protects new files, external edits and the server's single workflow file", () => {
  const file = { name: "sample.ts", source: "initial", workflows: [], problems: [] };
  const files: WorkflowDefinitionFiles = {
    files: [file],
    single: false,
    directory: "/work",
    revision: 2,
    problems: [],
    problem: null,
  };
  const save = {
    type: "save",
    baseline: file.source,
    input: { name: file.name, source: "edited" },
  } as const;
  const remove = { type: "remove", baseline: file.source, input: { name: file.name } } as const;
  expect(fileProblem(files, save)).toBeNull();
  expect(fileProblem(files, { ...save, baseline: null })).toMatch(/changed/);
  expect(fileProblem({ ...files, files: [] }, save)).toMatch(/changed/);
  expect(fileProblem({ ...files, files: [{ ...file, source: "other" }] }, remove)).toMatch(
    /changed/,
  );
  expect(fileProblem({ ...files, single: true }, remove)).toMatch(/one workflow/);
});
