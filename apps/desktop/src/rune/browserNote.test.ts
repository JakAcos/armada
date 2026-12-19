import { assert, it } from "@effect/vitest";
import { formatComposerContextReference } from "@t3tools/shared/composerContextReferences";
import { prepare, revise, type Note } from "./browserNote.ts";
import { compose, display, InvalidContext } from "./composerContext.ts";
const selection: typeof Note.Type = {
  kind: "page",
  pageUrl: "http://demo:5173/checkout?ticket=unused#private",
  pageTitle: "Checkout",
  comment: "   Move the action above the fold. ",
  strokes: 2,
  regions: 1,
  elements: [
    {
      tagName: "button",
      selector: "#pay",
      htmlPreview: '<button id="pay">',
      styles: "display: block;",
      rect: { x: 4, y: 6, width: 60, height: 26 },
      viewport: { width: 500, height: 280 },
      url: "http://demo:5173/checkout",
    },
  ],
  screenshot: { id: "picture", sizeBytes: 48 },
};
it("persists an annotation with only its linked image and omits private parts of the page address", () => {
  const { record, image } = prepare(selection, "note", "now");
  assert.ok(record && image);
  assert.equal(record.targetSummary, "1 selected element, 1 marked region, 2 drawings");
  assert.equal(record.screenshotContextId, image.contextId);
  const updated = revise({ kind: "revisePage", comment: "refine spacing", record }, "new");
  assert.notEqual(updated.contextId, record.contextId);
  assert.equal(updated.label, "refine spacing");
  assert.equal(updated.screenshotContextId, image.contextId);
  assert.equal(record.pageUrl, "http://demo:5173/checkout");
  assert.equal(record.elements?.[0]?.pageUrl, record.pageUrl);
  const text = formatComposerContextReference(record);
  const context = { version: 1 as const, records: [record, image] };
  const draft = display(text, context);
  assert.ok(draft.context);
  assert.deepEqual(draft.context.records, context.records);
  assert.deepEqual(compose(draft.text, draft.context), { text, context });
  assert.instanceOf(compose(draft.text, { ...draft.context, records: [record] }), InvalidContext);
  assert.instanceOf(
    compose(draft.text, {
      ...draft.context,
      records: [record, image, { ...image, contextId: record.contextId }],
    }),
    InvalidContext,
  );
});
it("rejects a navigation between selection and submission, and keeps an explicitly text-only note image-free", () => {
  assert.ok(prepare({ ...selection, pageUrl: "http://demo:5173/next" }, "note", "now").error);
  const { record, image } = prepare(
    {
      ...selection,
      pageUrl: "https://demo/api/assets/temporary/key",
      elements: [],
      screenshot: null,
      regions: 0,
      strokes: 0,
    },
    "note",
    "now",
  );
  assert.equal(record?.pageUrl, "https://demo/");
  assert.isUndefined(record?.screenshotContextId);
  assert.isUndefined(image);
});
