import { assert, it } from "@effect/vitest";
import { ComposerContextId, MessageId } from "@t3tools/contracts";
import { formatComposerContextReference } from "@t3tools/shared/composerContextReferences";
import * as DateTime from "effect/DateTime";
import { display } from "./composerContext.ts";
import { prepare } from "./browserNote.ts";
import { prepareEdit } from "./queue.ts";

it("keeps queued files on text-only edits, removes their bound references and rejects stale saves", () => {
  const version = "2026-10-13T14:31:00.000Z";
  const image = {
    type: "image",
    id: "first",
    name: "one.png",
    mimeType: "image/png",
    sizeBytes: 31,
  } as const;
  const record = {
    kind: "image",
    attachmentId: image.id,
    name: image.name,
    mimeType: image.mimeType,
    sizeBytes: image.sizeBytes,
    version: 1,
    contextId: ComposerContextId.make("image_first"),
    label: image.name,
  } as const;
  const next = { ...image, id: "second", name: "two.png" };
  const message = {
    id: MessageId.make("message"),
    text: "Read " + formatComposerContextReference(record),
    updatedAt: DateTime.makeUnsafe(version),
    attachments: [image],
    context: { version: 1, records: [record] },
  } as const;
  const request = {
    type: "edit",
    text: "Read " + formatComposerContextReference(record),
    version,
    removed: [],
    attachments: [],
  } as const;
  assert.deepEqual(prepareEdit(message, request, []), { text: request.text });
  const inline = display(request.text, message.context);
  assert.ok(inline.context);
  assert.deepEqual(prepareEdit(message, { ...request, ...inline }, []), {
    text: request.text,
    edit: {
      messageId: message.id,
      attachments: [image],
      context: { version: 1, records: [record] },
    },
  });
  assert.deepEqual(
    prepareEdit(
      message,
      { ...request, text: "Keep this", context: { records: [], spans: [] } },
      [],
    ),
    {
      text: "Keep this",
      edit: { messageId: message.id, attachments: [image], context: { version: 1, records: [] } },
    },
  );
  const remove = { ...request, removed: [image.id] };
  assert.deepEqual(prepareEdit(message, remove, [next]), {
    text: "Read",
    edit: { messageId: message.id, attachments: [next], context: { version: 1, records: [] } },
  });
  assert.isTrue("_tag" in prepareEdit(message, { ...request, version: "older" }, []));
  const file = { ...image, type: "file", mimeType: "text/plain", name: "readme.txt" } as const;
  const ref = {
    ...record,
    kind: "file",
    label: file.name,
    contextId: ComposerContextId.make("file_one"),
  } as const;
  const withFile = {
    ...message,
    attachments: [file, next],
    text: formatComposerContextReference(ref),
    context: { version: 1, records: [ref] },
  } as const;
  const cleared = { ...request, text: "Keep the picture", context: { records: [], spans: [] } };
  assert.deepEqual(prepareEdit(withFile, cleared, []), {
    text: cleared.text,
    edit: { messageId: message.id, attachments: [next], context: { version: 1, records: [] } },
  });
  assert.isTrue("_tag" in prepareEdit(undefined, request, []));
  assert.isTrue("_tag" in prepareEdit(message, { ...remove, text: "" }, []));
});

it("remaps a new annotation's upload and removes its screenshot only with the last reference", () => {
  const version = "2026-10-13T14:31:00.000Z";
  const { image, record } = prepare(
    {
      kind: "page",
      pageUrl: "https://example.com",
      pageTitle: "Page",
      regions: 1,
      strokes: 0,
      elements: [],
      comment: "layout",
      screenshot: { id: "local", sizeBytes: 22 },
    },
    "annotation",
    "now",
  );
  assert.ok(image && record);
  const uploaded = {
    type: "image",
    id: "server",
    name: image.name,
    mimeType: image.mimeType,
    sizeBytes: 22,
  } as const;
  const text = "Improve " + formatComposerContextReference(record);
  const context = { version: 1, records: [record, image] } as const;
  const message = {
    text: "Improve",
    id: MessageId.make("message"),
    updatedAt: DateTime.makeUnsafe(version),
    attachments: [],
  };
  const request = {
    type: "edit",
    version,
    removed: [],
    attachments: [{ localId: "local", name: image.name, path: "/private/staged" }],
    ...display(text, context),
  } as const;
  const synced = { version: 1 as const, records: [record, { ...image, attachmentId: "server" }] };
  assert.deepEqual(prepareEdit(message, request, [uploaded]), {
    text,
    edit: { messageId: message.id, attachments: [uploaded], context: synced },
  });
  const saved = { ...message, text, attachments: [uploaded], context: synced };
  const cleared = {
    ...request,
    text: "Improve",
    context: { records: [], spans: [] },
    attachments: [],
  };
  assert.deepEqual(prepareEdit(saved, cleared, []), {
    text: "Improve",
    edit: { messageId: message.id, attachments: [], context: { version: 1, records: [] } },
  });
  const { screenshotContextId: _, ...note } = record;
  assert.deepEqual(
    prepareEdit(
      saved,
      { ...request, attachments: [], removed: ["server"], ...display(text, synced) },
      [],
    ),
    {
      text,
      edit: { messageId: message.id, attachments: [], context: { version: 1, records: [note] } },
    },
  );
});
