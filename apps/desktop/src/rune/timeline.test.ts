import { assert, describe, it } from "@effect/vitest";
import * as Option from "effect/Option";
import { decode } from "./commands.ts";
import { inspect } from "./privateInput.ts";
import { reportCard } from "./reports.ts";
import { ThreadId, TurnItemId } from "@t3tools/contracts";
import * as DateTime from "effect/DateTime";
import { approvalText, content, splice } from "./timeline.ts";
import { initializeGT } from "gt-i18n";

await initializeGT({ defaultLocale: "en" });

describe("Rune desktop protocol", () => {
  it("offers the scrubbed outline first, even for an answered report with conversation text", () => {
    const trace = {
      turns: 1,
      textTurns: 1,
      truncated: false,
      entries: [{ turn: 1, type: "user", length: 11, text: "private log" }],
    } as const;
    const preview = {
      kind: "bug",
      subject: "editor",
      expected: "Open",
      actual: "Closed",
      workaround: "",
      trace,
    } as const;
    const answered = reportCard({ preview, feedbackStatus: "sent" }, "local");
    assert.isFalse(answered.report.pending);
    assert.notInclude(JSON.stringify(answered.report.outline), "private log");
    assert.include(JSON.stringify(answered.report.conversation), "private log");
    const pending = {
      preview: { ...preview, trace: null },
      feedbackStatus: "pending",
      conversationTrace: trace,
    } as const;
    assert.isTrue(reportCard(pending, "local").report.pending);
    assert.isFalse(reportCard(pending, "inherited").report.pending);
    assert.isFalse(reportCard(pending, "synthetic").report.pending);
    assert.isUndefined(
      reportCard({ preview: pending.preview, feedbackStatus: "pending" }, "local").report
        .conversation,
    );
    const command = { action: "declineReport", threadId: "thread", itemId: "item" };
    assert.isTrue(Option.isSome(decode(JSON.stringify({ id: 7, command }))));
    assert.isTrue(
      Option.isNone(
        decode(JSON.stringify({ id: 8, command: { ...command, action: "sendReport" } })),
      ),
    );
  });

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

  it("marks withheld output for fetching and separates tool images from readable content", () => {
    const item = {
      id: TurnItemId.make("step"),
      threadId: ThreadId.make("original"),
      runId: null,
      nodeId: null,
      providerThreadId: null,
      providerTurnId: null,
      nativeItemRef: null,
      parentItemId: null,
      ordinal: 1,
      status: "completed",
      title: null,
      startedAt: null,
      completedAt: null,
      updatedAt: DateTime.makeUnsafe("2026-10-01T00:00:00Z"),
      type: "dynamic_tool",
      toolName: "inspect",
      input: { retry: false, text: "example" },
    } as const;
    const compact = content({ ...item, outputOmitted: true }, "inherited");
    assert.include(compact, { fetchRevision: "2026-10-01T00:00:00.000Z" });
    assert.include(content({ ...item, status: "running", outputOmitted: true }, "local"), {
      fetchRevision: "live",
    });
    const visible = content(
      {
        ...item,
        output: {
          content: [
            { type: "text", text: "Capture complete" },
            { type: "image", mimeType: "image/png", data: "aW1hZ2U=" },
          ],
        },
      },
      "inherited",
    );
    assert.include(visible, {
      detail: "Capture complete",
      arguments: "retry: false\ntext: example",
    });
    assert.notProperty(visible, "fetchRevision");
    assert.notInclude(JSON.stringify(visible), "aW1hZ2U=");
    assert.deepEqual("toolImages" in visible && visible.toolImages, [
      { threadId: item.threadId, itemId: item.id, index: 0 },
    ]);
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
