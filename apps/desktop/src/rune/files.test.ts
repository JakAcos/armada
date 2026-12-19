import { assert, it } from "@effect/vitest";
import { saveConflict } from "./files.ts";

it("protects concurrent edits, incomplete previews and existing names on save", () => {
  const file = { relativePath: "notes", contents: "one", byteLength: 3, truncated: false };
  assert.isNull(saveConflict(file, "one"));
  assert.isNotNull(saveConflict(file, "two"));
  assert.isNotNull(saveConflict(file, null));
  assert.isNotNull(saveConflict({ ...file, readOnly: true }, "one"));
  assert.isNotNull(saveConflict({ ...file, truncated: true }, "one"));
  assert.isNotNull(saveConflict({ ...file, contents: "a\0b" }, "a\0b"));
  const missing = { ...file, exists: false, contents: "", byteLength: 0 };
  assert.isNotNull(saveConflict(missing, ""));
  assert.isNull(saveConflict(missing, null));
});
