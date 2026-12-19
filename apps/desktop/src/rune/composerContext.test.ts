import { assert, it } from "@effect/vitest";
import { terminalContextRecord } from "@t3tools/client-runtime/composer-context-records";
import {
  projectComposerContextForProvider,
  formatComposerContextReference,
} from "@t3tools/shared/composerContextReferences";
import { compose, display, InvalidContext } from "./composerContext.ts";

const record = terminalContextRecord({
  id: "out",
  terminalId: "1",
  terminalLabel: "Build 🦊",
  lineStart: 4,
  lineEnd: 6,
  text: "retry queue full\r\n",
});
const context = { version: 1, records: [record] } as const;
const ref = formatComposerContextReference(record);

it("round trips repeated inline references at byte offsets without turning code into context", () => {
  const text = "  前 🪴 " + ref + " / " + ref + "\n```\n" + ref + "\n```";
  const result = display(text, context);
  assert.ok(result.context);
  assert.equal(result.context.records.length, 1);
  assert.equal(result.context.spans.length, 2);
  assert.equal(result.context.spans[0]?.start, Buffer.byteLength("  前 🪴 "));
  assert.equal(
    result.text,
    "  前 🪴 Build 🦊 lines 4-6 / Build 🦊 lines 4-6\n```\n" + ref + "\n```",
  );
  const message = compose(result.text, result.context);
  assert.deepEqual(message, { text: text.trim(), context });
  assert.equal(
    projectComposerContextForProvider({ text: text.trim(), records: context.records }).split(
      "retry queue full",
    ).length,
    2,
  );
});

it("rejects shifted, hidden or unbound references instead of sending the wrong selection", () => {
  const result = display("try " + ref, context);
  assert.ok(result.context);
  const changed = (text: string) =>
    assert.instanceOf(compose(text, result.context), InvalidContext);
  changed("🪴 " + result.text);
  changed("```\n" + record.label + "\n```");
  assert.instanceOf(compose(result.text, { ...result.context, spans: [] }), InvalidContext);
  assert.instanceOf(compose(result.text, { ...result.context, records: [] }), InvalidContext);
  assert.deepEqual(compose(result.text, undefined), { text: result.text });
});
