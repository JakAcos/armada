import {
  COMPOSER_CONTEXT_PAGE_TITLE_MAX_CHARS,
  COMPOSER_CONTEXT_PAGE_URL_MAX_CHARS,
  COMPOSER_CONTEXT_SHORT_STRING_MAX_CHARS,
  COMPOSER_CONTEXT_TAG_NAME_MAX_CHARS,
  COMPOSER_CONTEXT_ELEMENT_STYLES_MAX_CHARS,
  COMPOSER_CONTEXT_PREVIEW_COMMENT_MAX_CHARS,
  COMPOSER_CONTEXT_PREVIEW_ELEMENTS_MAX,
  COMPOSER_CONTEXT_PREVIEW_STYLE_CHANGES_MAX,
  type ComposerContextId,
  type PreviewAnnotationContextRecord,
  type PickedElementPayload,
  type PickedElementStackFrame,
  type PreviewAnnotationPayload,
} from "@t3tools/contracts";
import { clampContextText } from "../composerContextRecords.ts";
import { graphemeCutIndex, trimCutPrefix } from "@t3tools/shared/String";
import {
  sanitizeComposerContextLabel,
  toKindScopedComposerContextId,
} from "@t3tools/shared/composerContextReferences";
import { splitsSurrogatePair } from "@t3tools/shared/assistantCitations";

const ELEMENT_CONTEXT_HTML_PREVIEW_LIMIT = 4000;
const ELEMENT_CONTEXT_STYLES_LIMIT = 4000;

export interface ElementContextSelection {
  pageUrl: string;
  pageTitle: string | null;
  tagName: string;
  selector: string | null;
  htmlPreview: string;
  componentName: string | null;
  source: PickedElementStackFrame | null;
  styles: string;
}

function truncateString(value: string, limit: number): string {
  if (value.length <= limit) return value;
  const cut = Math.max(0, limit - 1);
  return `${value.slice(0, splitsSurrogatePair(value, cut) ? cut - 1 : cut)}…`;
}

function clampPageUrl(pageUrl: string): string {
  return truncateString(pageUrl, COMPOSER_CONTEXT_PAGE_URL_MAX_CHARS);
}

function clampPageTitle(pageTitle: string | null): string | null {
  return pageTitle === null
    ? null
    : truncateString(pageTitle, COMPOSER_CONTEXT_PAGE_TITLE_MAX_CHARS);
}

function clampOptionalShortString(value: string | null | undefined): string | null {
  const trimmed = value?.trim();
  return trimmed ? truncateString(trimmed, COMPOSER_CONTEXT_SHORT_STRING_MAX_CHARS) : null;
}

function normalizeNonNegativeInt(value: number | null | undefined): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
}

function normalizeText(value: string): string {
  return value.replace(/\r\n/g, "\n").replace(/^\n+|\n+$/g, "");
}

/** Clamps string fields to keep large outerHTML payloads within localStorage limits. */
export function normalizeElementContextSelection(
  raw: PickedElementPayload,
): ElementContextSelection | null {
  const pageUrl = raw.pageUrl.trim();
  const tagName = raw.tagName.trim().toLowerCase();
  if (pageUrl.length === 0 || tagName.length === 0) {
    return null;
  }
  const stackFrame = raw.source ?? raw.stack[0] ?? null;
  return {
    pageUrl: clampPageUrl(pageUrl),
    pageTitle: clampPageTitle(raw.pageTitle?.trim() ?? null),
    tagName: truncateString(tagName, COMPOSER_CONTEXT_TAG_NAME_MAX_CHARS),
    selector: clampOptionalShortString(raw.selector),
    htmlPreview: truncateString(normalizeText(raw.htmlPreview), ELEMENT_CONTEXT_HTML_PREVIEW_LIMIT),
    componentName: clampOptionalShortString(raw.componentName),
    source: stackFrame
      ? {
          functionName: clampOptionalShortString(stackFrame.functionName),
          fileName: clampOptionalShortString(stackFrame.fileName),
          lineNumber: normalizeNonNegativeInt(stackFrame.lineNumber),
          columnNumber: normalizeNonNegativeInt(stackFrame.columnNumber),
        }
      : null,
    styles: truncateString(normalizeText(raw.styles), ELEMENT_CONTEXT_STYLES_LIMIT),
  };
}

export function elementContextToPreviewAnnotation(
  element: ElementContextSelection,
  id: string,
  pickedAt: string,
): PreviewAnnotationPayload {
  return {
    id,
    pageUrl: element.pageUrl,
    pageTitle: element.pageTitle,
    comment: "",
    elements: [
      {
        id,
        element: { ...element, stack: [], pickedAt },
        rect: { x: 0, y: 0, width: 0, height: 0 },
      },
    ],
    regions: [],
    strokes: [],
    styleChanges: [],
    screenshot: null,
    createdAt: pickedAt,
  };
}

const PREVIEW_LABEL_MAX_CHARS = 48;
export function previewAnnotationLabel(
  annotation: Pick<PreviewAnnotationPayload, "comment" | "pageTitle">,
  fallback = "Preview annotation",
): string {
  const comment = annotation.comment.trim().replace(/\s+/g, " ");
  if (comment) {
    if (comment.length <= PREVIEW_LABEL_MAX_CHARS) return comment;
    const characters = Array.from(comment);
    let end = 0;
    for (let units = 0; units + characters[end]!.length < PREVIEW_LABEL_MAX_CHARS; end++) {
      units += characters[end]!.length;
    }
    end = graphemeCutIndex(characters, end);
    return `${trimCutPrefix(characters.slice(0, end).join(""), characters[end] ?? "")}…`;
  }
  return annotation.pageTitle?.trim() || fallback;
}

export function previewAnnotationContextId(annotationId: string): ComposerContextId {
  return toKindScopedComposerContextId("preview-annotation", annotationId);
}

type Selection = Pick<
  PreviewAnnotationPayload,
  "id" | "pageUrl" | "pageTitle" | "comment" | "elements" | "styleChanges"
> & {
  readonly regions: { readonly length: number };
  readonly strokes: { readonly length: number };
};
// Stored in the record and read by the agent, so it stays English.
function previewAnnotationTargetSummary(annotation: Selection): string {
  const parts: string[] = [];
  const plural = (count: number, noun: string) => `${count} ${noun}${count === 1 ? "" : "s"}`;
  if (annotation.elements.length > 0)
    parts.push(plural(annotation.elements.length, "selected element"));
  if (annotation.regions.length > 0) parts.push(plural(annotation.regions.length, "marked region"));
  if (annotation.strokes.length > 0) parts.push(plural(annotation.strokes.length, "drawing"));
  return parts.join(", ");
}

export function previewAnnotationContextRecord(
  annotation: Selection,
  options?: { screenshotContextId?: string | undefined },
): PreviewAnnotationContextRecord {
  // The screenshot still shows every target; the record keeps as many as it can hold.
  const targets = annotation.elements
    .flatMap((target) => {
      const element = normalizeElementContextSelection(target.element);
      return element ? [{ id: target.id, element }] : [];
    })
    .slice(0, COMPOSER_CONTEXT_PREVIEW_ELEMENTS_MAX);
  const styleChanges = annotation.styleChanges.slice(0, COMPOSER_CONTEXT_PREVIEW_STYLE_CHANGES_MAX);
  return {
    version: 1,
    contextId: previewAnnotationContextId(annotation.id),
    kind: "preview-annotation",
    label: sanitizeComposerContextLabel(previewAnnotationLabel(annotation), "preview-annotation"),
    annotationId: annotation.id,
    pageUrl: clampPageUrl(annotation.pageUrl),
    pageTitle: clampPageTitle(annotation.pageTitle),
    comment: clampContextText(
      annotation.comment.trim(),
      COMPOSER_CONTEXT_PREVIEW_COMMENT_MAX_CHARS,
    ),
    targetSummary: previewAnnotationTargetSummary(annotation),
    styleChanges: styleChanges.map((change) =>
      truncateString(
        `${change.property}: ${change.previousValue || "(unset)"} → ${change.value}`,
        COMPOSER_CONTEXT_SHORT_STRING_MAX_CHARS,
      ),
    ),
    ...(targets.length > 0
      ? {
          elements: targets.map((target) => target.element),
          elementIds: targets.map((target) => target.id),
        }
      : {}),
    styleChangeDetails: styleChanges.map((change) => ({
      ...change,
      selector: clampOptionalShortString(change.selector),
      previousValue: truncateString(
        change.previousValue,
        COMPOSER_CONTEXT_ELEMENT_STYLES_MAX_CHARS,
      ),
      value: truncateString(change.value, COMPOSER_CONTEXT_ELEMENT_STYLES_MAX_CHARS),
    })),
    ...(annotation.regions.length > 0 ? { regionCount: annotation.regions.length } : {}),
    ...(annotation.strokes.length > 0 ? { strokeCount: annotation.strokes.length } : {}),
    ...(options?.screenshotContextId !== undefined
      ? { screenshotContextId: toKindScopedComposerContextId("image", options.screenshotContextId) }
      : {}),
  };
}
