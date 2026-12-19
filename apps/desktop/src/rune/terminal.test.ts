import { assert, it } from "@effect/vitest";
import {
  applyTerminalAttachStreamEvent,
  nextTerminalAttachSeedState,
} from "@t3tools/client-runtime/state/terminal";
import { projectOutput } from "./terminal.ts";

it("sends terminal deltas once and restores modes when another surface attaches after clear", () => {
  const target = { threadId: "thread", terminalId: "shell" };
  const project = projectOutput();
  let state = applyTerminalAttachStreamEvent(nextTerminalAttachSeedState(), {
    type: "snapshot",
    snapshot: {
      ...target,
      pid: 42,
      history: "\x1b[?2004hfirst",
      cwd: "/work",
      worktreePath: null,
      exitCode: null,
      exitSignal: null,
      label: "sh",
      status: "running",
      updatedAt: "2026-12-19T01:23:45Z",
      supportsConditionalWrites: true,
    },
  });
  assert.deepEqual(project(state), {
    reset: true,
    data: "\x1b[?2004hfirst",
    status: "running",
    pid: 42,
    error: null,
    grid: null,
  });
  state = applyTerminalAttachStreamEvent(state, { ...target, type: "output", data: " second" });
  assert.equal(project(state).data, " second");
  assert.equal(project(state).data, "");
  state = applyTerminalAttachStreamEvent(state, { ...target, type: "cleared" });
  const clear = project(state);
  assert.isFalse(clear.reset);
  assert.isTrue(clear.data.endsWith("\x1b[3J"));
  const replay = projectOutput()(state);
  assert.isTrue(replay.reset);
  assert.equal(replay.data, "\x1b[?2004hfirst second" + clear.data);
});
