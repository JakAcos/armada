import { proposedPlanPreview } from "@t3tools/shared/proposedPlanText";
import { mSource, msg } from "gt-react";
import type { MessageResolver } from "./i18n/messages";
export {
  buildProposedPlanMarkdownFilename,
  normalizePlanMarkdownForExport,
} from "@t3tools/shared/proposedPlanText";

export function buildCollapsedProposedPlanPreviewMarkdown(
  planMarkdown: string,
  options?: {
    maxLines?: number;
  },
  resolve: MessageResolver = mSource,
): string {
  return (
    proposedPlanPreview(planMarkdown, options?.maxLines ?? 8) ??
    resolve(msg("Plan preview unavailable."))
  );
}

export const PLAN_IMPLEMENTATION_PROMPT_PREFIX = "PLEASE IMPLEMENT THIS PLAN:\n";

export function downloadPlanAsTextFile(filename: string, contents: string): void {
  const blob = new Blob([contents], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  anchor.click();
  window.setTimeout(() => {
    URL.revokeObjectURL(url);
  }, 0);
}
