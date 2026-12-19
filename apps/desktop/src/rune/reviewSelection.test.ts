import { assert, it } from "@effect/vitest";
import { build, containsCredential, type Selection } from "./reviewSelection.ts";

const lines: (typeof Selection.Type)["target"]["lines"] = [
  {
    change: "delete",
    oldLineNumber: 43,
    newLineNumber: null,
    oldPosition: 43,
    newPosition: 44,
    content: "wrong",
  },
  {
    change: "add",
    oldLineNumber: null,
    newLineNumber: 44,
    oldPosition: 44,
    newPosition: 44,
    content: "right",
  },
  {
    change: "context",
    oldLineNumber: 78,
    newLineNumber: 79,
    oldPosition: 78,
    newPosition: 79,
    content: "unchanged",
  },
];

it("formats separate diff hunks and preserves the original row indices when a comment changes", () => {
  const original = build(
    {
      kind: "excerpt",
      comment: "fix",
      target: {
        sectionId: "working-tree",
        sectionTitle: "Uncommitted changes",
        filePath: "src/run.ts",
        startIndex: 12,
        lines,
      },
    },
    "one",
  );
  assert.equal(original.diff, "@@ -43,1 +44,1 @@\n-wrong\n+right\n@@ -78,1 +79,1 @@\n unchanged");
  const next = build({ kind: "revise", record: original, comment: " use this " }, "two");
  assert.notEqual(next.contextId, original.contextId);
  assert.equal(next.text, "use this");
  assert.equal(next.startIndex, 12);
  assert.equal(next.endIndex, 14);
  assert.equal(next.diff, original.diff);
});

it("switches file comments to plain code excerpts when the note is removed", () => {
  const original = build(
    {
      kind: "excerpt",
      comment: "check",
      target: {
        sectionId: "file:src/run.ts",
        sectionTitle: "File comment",
        filePath: "src/run.ts",
        startIndex: 78,
        lines: [lines[2]!],
      },
    },
    "one",
  );
  const next = build({ kind: "revise", record: original, comment: "" }, "two");
  assert.equal(next.sectionTitle, "File excerpt");
  assert.equal(next.rangeLabel, "L79");
  assert.equal(next.diff, "unchanged");
  assert.equal(next.startIndex, 78);
});

it("checks diff content without its change markers for credentials before it reaches the prompt", () => {
  const credential = "ghp_" + "aB3dEF5gH7jK9mN1pQ2rS4tU6vW8xY0zA".repeat(2).slice(0, 36);
  const original = build(
    {
      kind: "excerpt",
      comment: "check",
      target: {
        sectionId: "working-tree",
        sectionTitle: "Uncommitted changes",
        filePath: ".env",
        startIndex: 0,
        lines: [{ ...lines[1]!, content: "GITHUB_TOKEN=" + credential }],
      },
    },
    "one",
  );
  assert.isTrue(containsCredential(original));
  assert.isTrue(containsCredential({ ...original, diff: "", text: credential }));
  assert.isFalse(containsCredential({ ...original, diff: "+GITHUB_TOKEN=example" }));
});
