import { assert, it } from "@effect/vitest";
import {
  ProjectId,
  ProviderInstanceId,
  ScheduledTaskId,
  ThreadId,
  type ScheduledTask,
} from "@t3tools/contracts";
import * as Schema from "effect/Schema";
import { initializeGT } from "gt-i18n";
import { editor, Fields, prepare, taskSummary } from "./taskDraft.ts";

await initializeGT({ defaultLocale: "en" });

const saved = {
  id: ScheduledTaskId.make("hook"),
  title: "Release",
  prompt: "Read {{body.tag}}",
  enabled: true,
  schedule: {
    type: "webhook",
    signature: { header: "x-signature", encoding: "hex", prefix: "sha256=" },
  },
  webhook: { path: "/hooks/private", url: "https://host.invalid/hooks/private", hasSecret: true },
  projectId: ProjectId.make("project"),
  threadId: null,
  sendMode: "queue",
  workspaceStrategy: { type: "worktree", baseRef: "trunk" },
  modelSelection: { instanceId: ProviderInstanceId.make("provider"), model: "small" },
  runtimeMode: "full-access",
  interactionMode: "default",
  createdBy: "user",
  creationSource: "web",
  createdAt: "2026-10-09T14:00:00.000Z",
  updatedAt: "2026-10-09T14:00:00.000Z",
  nextRunAt: null,
  lastRunAt: null,
  lastRunStatus: "succeeded",
  lastRunQueued: true,
  lastRunError: null,
  runCount: 1,
} satisfies ScheduledTask;
const capabilities = { once: true, modes: true, gate: true, steer: true, webhookDenial: undefined };
const parse = Schema.decodeUnknownSync(Fields);

it("keeps URL tokens out of lists and edits, and applies policy before confirmation", () => {
  const draft = editor(saved, 0);
  const summary = taskSummary(saved);
  assert.equal(summary.status, "queued");
  assert.notInclude(JSON.stringify([summary, draft]), "/hooks/private");
  const fields = parse(draft);
  assert.property(
    prepare(fields, saved, { ...capabilities, webhookDenial: "Not available" }, "trunk"),
    "error",
  );
  const result = prepare(fields, saved, capabilities, "trunk", {
    organization: "Company",
    lockedSettings: [],
    limits: { maxRuntimeMode: "approval-required" },
  });
  assert.containsAllKeys(result, ["input"]);
  if (!("input" in result)) return;
  assert.equal(result.input.runtimeMode, "approval-required");
  assert.deepEqual(result.input.schedule, { ...saved.schedule, maxDeliveryAgeMinutes: null });
});

it("does not turn unsupported destinations or scripts into a different schedule", () => {
  const fields = parse({
    ...editor(undefined, 0),
    title: "Check",
    prompt: "Read the file",
    projectId: saved.projectId,
    modelSelection: saved.modelSelection,
  });
  for (const change of [
    { threadMode: "fresh_session" as const },
    { threadId: "bound" },
    { gateScript: "check" },
    { sendMode: "auto" as const },
    { timeOfDay: "12:75" },
    { scheduleMode: "once" as const },
  ]) {
    const outcome = prepare(
      { ...fields, ...change },
      undefined,
      { ...capabilities, modes: false, gate: false, steer: false, once: false },
      "trunk",
    );
    assert.property(outcome, "error");
  }
});

it("continues a thread in a non-Git project without requiring a hidden worktree base", () => {
  const draft = parse({
    ...editor(undefined, 0),
    title: "Check",
    prompt: "Review the notes",
    projectId: saved.projectId,
    modelSelection: saved.modelSelection,
    threadMode: "continue",
    threadId: "discussion",
  });
  const result = prepare(draft, undefined, capabilities, "");
  assert.deepInclude("input" in result ? result.input : result, {
    threadId: ThreadId.make("discussion"),
    workspaceStrategy: { type: "root" },
  });
});
