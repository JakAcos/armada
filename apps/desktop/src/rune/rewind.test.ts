import { assert, it } from "@effect/vitest";
import { CheckpointId, RunId } from "@t3tools/contracts";
import { section } from "./checkpoints.ts";
import { accepts } from "./rewind.ts";

it("rejects a changed rewind boundary or destination before touching history", () => {
  const checkpointId = CheckpointId.make("checkpoint");
  const lastRunId = RunId.make("last");
  const worktreePath = "/tasks/one";
  const preview = {
    checkpointId,
    lastRunId,
    worktreePath,
    turnCount: 1,
    files: ["notes.txt"],
    text: "review",
    restore: "files" as const,
  };
  const confirm = {
    checkpointId,
    lastRunId,
    worktreePath,
    restore: "files",
    destinations: ["/stage/0"],
    localIds: ["local-file"],
  } as const;
  assert.isTrue(accepts(preview, confirm));
  assert.isTrue(accepts(preview, { ...confirm, restore: null }));
  assert.isFalse(accepts({ ...preview, lastRunId: RunId.make("newer") }, confirm));
  assert.isFalse(accepts({ ...preview, checkpointId: CheckpointId.make("other") }, confirm));
  assert.isFalse(accepts({ ...preview, worktreePath: "/tasks/two" }, confirm));
  assert.isFalse(accepts({ ...preview, worktreePath: null, restore: null }, confirm));
  assert.isFalse(accepts({ ...preview, restore: "repositories" }, confirm));
  assert.isFalse(accepts(preview, { ...confirm, destinations: [] }));
  assert.isFalse(accepts(preview, { ...confirm, localIds: [] }));
});

it("keeps a marker in source code and separates a truncated patch from the diff parser", () => {
  const diff = "@@ -1 +1 @@\n-previous\n+[truncated]\n";
  assert.deepEqual(section(diff), { diff, truncated: false });
  assert.deepEqual(section(diff + "\n\n[truncated]"), { diff, truncated: true });
});
