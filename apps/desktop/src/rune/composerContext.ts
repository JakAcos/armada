import {
  COMPOSER_CONTEXT_MAX_RECORDS,
  ComposerContextId,
  ComposerContextRecord,
  NonNegativeInt,
  OrchestrationMessageContext,
  PROVIDER_SEND_TURN_MAX_INPUT_CHARS,
} from "@t3tools/contracts";
import {
  collectComposerContextReferences,
  formatComposerContextReference,
  sanitizeComposerContextLabel,
} from "@t3tools/shared/composerContextReferences";
import * as Schema from "effect/Schema";

const Span = Schema.Struct({
  contextId: ComposerContextId,
  start: NonNegativeInt,
  end: NonNegativeInt,
});
export const Draft = Schema.Struct({
  records: Schema.Array(ComposerContextRecord).check(
    Schema.isMaxLength(COMPOSER_CONTEXT_MAX_RECORDS),
  ),
  spans: Schema.Array(Span).check(Schema.isMaxLength(PROVIDER_SEND_TURN_MAX_INPUT_CHARS)),
});

export function screenshotId(record: ComposerContextRecord) {
  return record.kind === "preview-annotation" && "screenshotContextId" in record
    ? record.screenshotContextId
    : undefined;
}

export function label(record: ComposerContextRecord) {
  return sanitizeComposerContextLabel(record.label, record.kind).replace(/[\u2028\u2029]/g, " ");
}

// Rune indexes UTF-8 bytes. Wire references are Markdown, where the shared parser indexes UTF-16.
export function display(text: string, context: OrchestrationMessageContext | undefined) {
  if (!context?.records.length) return { text };
  const available = new Map(context.records.map((record) => [record.contextId, record]));
  const records = new Map<ComposerContextId, ComposerContextRecord>();
  const spans: (typeof Span.Type)[] = [];
  let prompt = "";
  let cursor = 0;
  let offset = 0;
  for (const ref of collectComposerContextReferences(text)) {
    const record = available.get(ref.contextId);
    if (!record || record.kind !== ref.kind) continue;
    const prefix = text.slice(cursor, ref.start);
    const visible = label(record);
    const start = offset + Buffer.byteLength(prefix);
    offset = start + Buffer.byteLength(visible);
    prompt += prefix + visible;
    spans.push({ contextId: record.contextId, start, end: offset });
    records.set(record.contextId, record);
    const linked = screenshotId(record);
    if (linked) {
      const image = available.get(linked);
      if (image?.kind === "image") records.set(linked, image);
    }
    cursor = ref.end;
  }
  return spans.length
    ? { text: prompt + text.slice(cursor), context: { records: [...records.values()], spans } }
    : { text };
}

export class InvalidContext extends Schema.TaggedError<InvalidContext>()("InvalidContext", {
  message: Schema.String,
}) {}
export const isInvalid = Schema.is(InvalidContext);
const accepts = Schema.is(OrchestrationMessageContext);
const stale = () =>
  new InvalidContext({ message: "A reference changed. Remove it and attach it again." });

export interface Message {
  readonly text: string;
  readonly context?: OrchestrationMessageContext;
}
export function compose(
  text: string,
  draft: typeof Draft.Type | undefined,
): Message | InvalidContext {
  if (!draft) return { text: text.trim() };
  const records = new Map(draft.records.map((record) => [record.contextId, record]));
  if (records.size !== draft.records.length) return stale();
  const bytes = Buffer.from(text);
  const used = new Set<ComposerContextId>();
  let cursor = 0;
  let prompt = "";
  for (const { contextId, start, end } of draft.spans) {
    const record = records.get(contextId);
    if (
      !record ||
      start < cursor ||
      end <= start ||
      end > bytes.length ||
      !bytes.subarray(start, end).equals(Buffer.from(label(record)))
    )
      return stale();
    prompt += bytes.toString("utf8", cursor, start) + formatComposerContextReference(record);
    used.add(contextId);
    const linked = screenshotId(record);
    if (linked) {
      if (records.get(linked)?.kind !== "image") return stale();
      used.add(linked);
    }
    cursor = end;
  }
  if (used.size !== records.size) return stale();
  prompt = (prompt + bytes.toString("utf8", cursor)).trim();
  if (prompt.length > PROVIDER_SEND_TURN_MAX_INPUT_CHARS)
    return new InvalidContext({
      message: "The message is too long with its references. Shorten it and try again.",
    });
  const context = { version: 1 as const, records: draft.records };
  if (!accepts(context))
    return new InvalidContext({
      message: "Too much context. Remove some references and try again.",
    });
  const references = collectComposerContextReferences(prompt);
  const attached = new Set(references.map((ref) => ref.contextId));
  if (draft.spans.some(({ contextId }) => !attached.has(contextId)))
    return new InvalidContext({
      message: "Move references outside the code block before sending.",
    });
  return { text: prompt, context };
}
