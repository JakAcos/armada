import { assert, it } from "@effect/vitest";
import { ComposerContextId, MessageId } from "@t3tools/contracts";
import { formatComposerContextReference } from "@t3tools/shared/composerContextReferences";
import * as DateTime from "effect/DateTime";
import { display } from "./composerContext.ts";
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
  assert.isTrue("_tag" in prepareEdit(undefined, request, []));
  assert.isTrue("_tag" in prepareEdit(message, { ...remove, text: "" }, []));
});
