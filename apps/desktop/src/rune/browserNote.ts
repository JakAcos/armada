import {
  previewAnnotationContextRecord,
  previewAnnotationContextId,
  previewAnnotationLabel,
} from "@t3tools/client-runtime/preview/annotations";
import { detectPastedSecrets } from "@t3tools/client-runtime/secret-request";
import {
  ChatAttachmentId,
  COMPOSER_CONTEXT_PREVIEW_COMMENT_MAX_CHARS,
  COMPOSER_CONTEXT_PREVIEW_ELEMENTS_MAX,
  type ImageContextRecord,
  NonNegativeInt,
  PreviewInspectionTarget,
  PreviewAnnotationContextRecord,
  PROVIDER_SEND_TURN_MAX_IMAGE_BYTES,
} from "@t3tools/contracts";
import {
  toKindScopedComposerContextId,
  sanitizeComposerContextLabel,
} from "@t3tools/shared/composerContextReferences";
import * as Schema from "effect/Schema";

const Count = NonNegativeInt.check(Schema.isLessThanOrEqualTo(128));
const Comment = Schema.String.check(Schema.isMaxLength(COMPOSER_CONTEXT_PREVIEW_COMMENT_MAX_CHARS));
export const Revision = Schema.Struct({
  kind: Schema.Literal("revisePage"),
  comment: Comment,
  record: PreviewAnnotationContextRecord,
});
export function revise(
  { record, comment }: typeof Revision.Type,
  id: string,
): PreviewAnnotationContextRecord {
  return {
    ...record,
    annotationId: id,
    contextId: previewAnnotationContextId(id),
    comment: comment.trim(),
    label: sanitizeComposerContextLabel(
      previewAnnotationLabel({ comment, pageTitle: record.pageTitle }),
      "preview-annotation",
    ),
  };
}
export const Note = Schema.Struct({
  kind: Schema.Literal("page"),
  comment: Comment,
  pageUrl: Schema.String.check(Schema.isMaxLength(2048)),
  pageTitle: Schema.String.check(Schema.isMaxLength(2048)),
  elements: Schema.Array(PreviewInspectionTarget).check(
    Schema.isMaxLength(COMPOSER_CONTEXT_PREVIEW_ELEMENTS_MAX),
  ),
  regions: Count,
  strokes: Count,
  screenshot: Schema.NullOr(
    Schema.Struct({
      id: ChatAttachmentId,
      sizeBytes: NonNegativeInt.check(
        Schema.isLessThanOrEqualTo(PROVIDER_SEND_TURN_MAX_IMAGE_BYTES),
      ),
    }),
  ),
});

function publicLocation(raw: string) {
  const url = URL.parse(raw);
  if (!url || !["https:", "http:"].includes(url.protocol)) return null;
  return url.origin + (url.pathname.startsWith("/api/") ? "/" : url.pathname);
}

export function prepare(request: typeof Note.Type, id: string, pickedAt: string) {
  const pageUrl = publicLocation(request.pageUrl);
  if (!pageUrl || request.elements.some((element) => publicLocation(element.url) !== pageUrl))
    return { error: "The page changed. Select the element again." };
  if (!request.elements.length && !request.screenshot && !request.comment.trim())
    return { error: "Select an element, include a screenshot, or add a note." };
  const pageTitle = request.pageTitle.trim() || null;
  if (detectPastedSecrets(request.comment) || detectPastedSecrets(pageTitle ?? ""))
    return { error: "This note or title may contain a secret. Remove it before attaching." };
  const record = previewAnnotationContextRecord(
    {
      id,
      pageUrl,
      pageTitle,
      comment: request.comment,
      regions: { length: request.regions },
      strokes: { length: request.strokes },
      styleChanges: [],
      elements: request.elements.map(({ tagName, selector, htmlPreview, styles, rect }, i) => ({
        id: String(i + 1),
        rect,
        element: {
          tagName,
          selector,
          htmlPreview,
          styles,
          pageUrl,
          pageTitle,
          stack: [],
          source: null,
          componentName: null,
          pickedAt,
        },
      })),
    },
    { screenshotContextId: request.screenshot?.id },
  );
  if (!request.screenshot) return { record };
  const image: ImageContextRecord = {
    kind: "image",
    version: 1,
    contextId: toKindScopedComposerContextId("image", request.screenshot.id),
    attachmentId: request.screenshot.id,
    name: "Browser annotation.png",
    label: "Browser annotation.png",
    mimeType: "image/png",
    sizeBytes: request.screenshot.sizeBytes,
  };
  return { record, image };
}
