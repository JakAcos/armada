import { detectPastedSecrets } from "@t3tools/client-runtime/secret-request";
import {
  COMPOSER_CONTEXT_REVIEW_DIFF_MAX_CHARS,
  COMPOSER_CONTEXT_REVIEW_TEXT_MAX_CHARS,
  NonNegativeInt,
  PositiveInt,
  ReviewCommentContextRecord,
  TrimmedNonEmptyString,
} from "@t3tools/contracts";
import {
  FILE_COMMENT_SECTION_TITLE,
  buildReviewCommentContextRecord,
  isFileReviewSectionId,
  resolveReviewCommentSectionTitle,
} from "@t3tools/shared/reviewCommentFormat";
import { toKindScopedComposerContextId } from "@t3tools/shared/composerContextReferences";
import * as Schema from "effect/Schema";

const Line = Schema.Struct({
  change: Schema.Literals(["context", "delete", "add"]),
  oldLineNumber: Schema.NullOr(PositiveInt),
  newLineNumber: Schema.NullOr(PositiveInt),
  oldPosition: PositiveInt,
  newPosition: PositiveInt,
  content: Schema.String,
});

const Comment = Schema.String.check(Schema.isMaxLength(COMPOSER_CONTEXT_REVIEW_TEXT_MAX_CHARS));
export const Selection = Schema.Struct({
  kind: Schema.Literal("excerpt"),
  target: Schema.Struct({
    sectionId: TrimmedNonEmptyString,
    sectionTitle: Schema.String,
    filePath: Schema.NonEmptyString,
    startIndex: NonNegativeInt,
    lines: Schema.NonEmptyArray(Line).check(
      Schema.isMaxLength(COMPOSER_CONTEXT_REVIEW_DIFF_MAX_CHARS),
    ),
  }),
  comment: Comment,
});
export const Edit = Schema.Struct({
  kind: Schema.Literal("revise"),
  record: ReviewCommentContextRecord,
  comment: Comment,
});

export function containsCredential(record: ReviewCommentContextRecord) {
  const source = isFileReviewSectionId(record.sectionId)
    ? record.diff
    : record.diff.replace(/^[+ -]/gm, "");
  return Boolean(detectPastedSecrets(source) || detectPastedSecrets(record.text));
}

export function build(request: typeof Selection.Type | typeof Edit.Type, id: string) {
  const text = request.comment.trim();
  const contextId = toKindScopedComposerContextId("review-comment", id);
  if (request.kind === "revise") {
    const { record } = request;
    const sectionTitle = isFileReviewSectionId(record.sectionId)
      ? resolveReviewCommentSectionTitle({
          sectionId: record.sectionId,
          sectionTitle: FILE_COMMENT_SECTION_TITLE,
          text,
        })
      : record.sectionTitle;
    return { ...record, contextId, text, sectionTitle };
  }
  const { target } = request;
  const { startIndex, lines } = target;
  // The native viewer sends only the selected rows. Keep their indices in the full file.
  const record = buildReviewCommentContextRecord(
    { ...target, startIndex: 0, endIndex: lines.length - 1 },
    text,
    contextId,
  );
  return { ...record, startIndex, endIndex: startIndex + lines.length - 1 };
}
