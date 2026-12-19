import { assert, describe, it } from "@effect/vitest";
import * as Option from "effect/Option";
import { decode } from "./commands.ts";
import { inspect } from "./privateInput.ts";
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

  it("keeps key values out of clipboard replies and accounts for previously stored names", () => {
    const token = "sk-or-v1-" + "b0".repeat(32);
    const draft =
      "CALLS (saved in `/home/test/secrets/files/" +
      "a".repeat(32) +
      "`; read it inside commands and never print it)";
    assert.deepEqual(inspect("first\nCALLS=" + token + "\nlast", draft), {
      names: ["CALLS"],
      remaining: "first\nlast",
      reserved: ["CALLS"],
    });
    const single = "\u2002CALLS=" + token;
    const start = Buffer.byteLength("\u2002CALLS=");
    assert.deepEqual(inspect(single, ""), {
      names: ["CALLS"],
      remaining: "",
      reserved: [],
      single: [start, start + token.length],
    });
    assert.deepEqual(inspect("regular clipboard text", draft), { names: [] });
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
