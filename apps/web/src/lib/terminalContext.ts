import {
  formatTerminalContextLabel,
  normalizeTerminalContextText,
  type TerminalContextSelection,
} from "@t3tools/client-runtime/composer-context-records";
export {
  formatTerminalContextLabel,
  normalizeTerminalContextText,
  type TerminalContextSelection,
} from "@t3tools/client-runtime/composer-context-records";
import type { ThreadId } from "@t3tools/contracts";
import { msg } from "gt-react";
import {
  formatComposerContextReference,
  toKindScopedComposerContextId,
} from "@t3tools/shared/composerContextReferences";
import type { MessageResolver } from "~/i18n/messages";

export interface TerminalContextDraft extends TerminalContextSelection {
  id: string;
  threadId: ThreadId;
  createdAt: string;
}

const INLINE_TERMINAL_CONTEXT_PLACEHOLDER = "\uFFFC";

export interface TerminalContextReferenceSource {
  id: string;
  terminalLabel: string;
  lineStart: number;
  lineEnd: number;
}

export function formatTerminalContextReference(context: TerminalContextReferenceSource): string {
  return formatComposerContextReference({
    kind: "terminal",
    contextId: toKindScopedComposerContextId("terminal", context.id),
    label: formatTerminalContextLabel(context),
  });
}

function hasTerminalContextText(context: { text: string }): boolean {
  return normalizeTerminalContextText(context.text).length > 0;
}

export function isTerminalContextExpired(context: { text: string }): boolean {
  return !hasTerminalContextText(context);
}

export function filterTerminalContextsWithText<T extends { text: string }>(
  contexts: ReadonlyArray<T>,
): T[] {
  return contexts.filter((context) => hasTerminalContextText(context));
}

export function terminalContextDisplayLabel(
  {
    terminalLabel,
    lineStart,
    lineEnd,
  }: Pick<TerminalContextSelection, "terminalLabel" | "lineStart" | "lineEnd">,
  resolve: MessageResolver,
): string {
  return lineStart === lineEnd
    ? resolve(msg`${{ terminalLabel }} line ${{ lineStart }}`)
    : resolve(msg`${{ terminalLabel }} lines ${{ lineStart }}-${{ lineEnd }}`);
}

export function terminalContextDisplayLabels(
  contexts: ReadonlyArray<TerminalContextReferenceSource>,
  resolve: MessageResolver,
): ReadonlyMap<string, string> {
  return new Map(
    contexts.map((context) => [
      toKindScopedComposerContextId("terminal", context.id),
      terminalContextDisplayLabel(context, resolve),
    ]),
  );
}

export function migrateLegacyTerminalContextPlaceholders(
  prompt: string,
  contexts: ReadonlyArray<TerminalContextReferenceSource>,
): string {
  if (!prompt.includes(INLINE_TERMINAL_CONTEXT_PLACEHOLDER)) return prompt;
  let index = 0;
  return prompt.replaceAll(INLINE_TERMINAL_CONTEXT_PLACEHOLDER, () => {
    const context = contexts[index];
    index += 1;
    return context ? formatTerminalContextReference(context) : "";
  });
}
