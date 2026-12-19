import { assert, describe, it } from "@effect/vitest";
import * as Option from "effect/Option";
import { decode } from "./commands.ts";
import { approvalText, splice } from "./timeline.ts";

describe("Rune desktop protocol", () => {
  it("replaces only changed rows when an answer streams, history grows, or a checkpoint rewinds", () => {
    const rows = ["request", "partial", "tool"];
    const apply = (next: string[]) => {
      const patch = splice(rows, next, Object.is);
      rows.splice(patch.start, patch.remove, ...patch.insert);
      assert.deepEqual(rows, next);
      return patch;
    };
    assert.deepEqual(apply(["request", "reply", "tool"]), {
      start: 1,
      remove: 1,
      insert: ["reply"],
    });
    assert.deepEqual(apply(["older", "request", "reply", "tool"]), {
      start: 0,
      remove: 0,
      insert: ["older"],
    });
    assert.deepEqual(apply(["older", "request"]), { start: 2, remove: 2, insert: [] });
    assert.deepEqual(apply(["older", "request"]), { start: 2, remove: 0, insert: [] });
    apply([]);
    apply(["new"]);
  });

  it("shows hidden controls and both ends of oversized approval commands", () => {
    assert.equal(approvalText("ls\u202e\rdir"), "ls[U+202E\\r]dir");
    const result = approvalText("start" + "x".repeat(110_000) + "end");
    assert.isTrue(result?.startsWith("start"));
    assert.include(result, "content omitted");
    assert.isTrue(result?.endsWith("end"));
  });

  it("rejects malformed requests and unknown decisions without echoing their contents", () => {
    const approve = { action: "approve", threadId: "t1", requestId: "req", decision: "decline" };
    assert.isTrue(Option.isSome(decode(JSON.stringify({ id: 1, command: approve }))));
    assert.isTrue(
      Option.isNone(decode(JSON.stringify({ id: 2, command: { ...approve, decision: "allow" } }))),
    );
    assert.isTrue(Option.isNone(decode('{"id":2')));
    assert.isTrue(
      Option.isNone(decode(JSON.stringify({ id: 3, command: { action: "select", threadId: "" } }))),
    );
  });
});
