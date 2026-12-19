import {
  responseContextRecord,
  responseOpening,
  responseSubagents,
  terminalContextRecord,
} from "@t3tools/client-runtime/composer-context-records";
import { detectPastedSecrets } from "@t3tools/client-runtime/secret-request";
import { EnvironmentThreads } from "@t3tools/client-runtime/state/threads";
import {
  ComposerContextRecord,
  NonNegativeInt,
  ThreadId,
  TrimmedNonEmptyString,
  TurnItemId,
} from "@t3tools/contracts";
import * as SecureRandom from "effect/crypto/SecureRandom";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import type { Clients } from "./clients.ts";
import { label } from "./composerContext.ts";
import * as Review from "./reviewSelection.ts";
import * as Page from "./browserNote.ts";
import * as DateTime from "effect/DateTime";

export const Command = Schema.Struct({
  action: Schema.Literal("reference"),
  request: Schema.Union([
    Page.Note,
    Page.Revision,
    Review.Selection,
    Review.Edit,
    Schema.Struct({
      kind: Schema.Literal("terminal"),
      terminalId: TrimmedNonEmptyString,
      terminalLabel: TrimmedNonEmptyString,
      lineStart: NonNegativeInt,
      lineEnd: NonNegativeInt,
      text: Schema.String,
    }),
    Schema.Struct({ kind: Schema.Literal("response"), threadId: ThreadId, itemId: TurnItemId }),
  ]),
});

const valid = Schema.is(ComposerContextRecord);
export const resolve = Effect.fn("Armada.references.resolve")(function* (
  { environmentId, registry, shells }: Clients,
  id: number,
  request: (typeof Command.Type)["request"],
) {
  const event = { type: "reference", id };
  const unavailable = { ...event, error: "That reference is no longer available." };
  const reply = (record: ComposerContextRecord) =>
    valid(record)
      ? { ...event, record, label: label(record) }
      : { ...event, error: "This reference is too large to attach." };
  const title = (threadId: ThreadId, host = environmentId) => {
    const state = registry.get(shells.stateValueAtom(host));
    return Option.getOrNull(state.snapshot)?.threads.find((thread) => thread.id === threadId)
      ?.title;
  };
  switch (request.kind) {
    case "revisePage": {
      if (detectPastedSecrets(request.comment))
        return { ...event, error: "This note may contain a secret. Remove it before attaching." };
      const random = yield* SecureRandom.SecureRandom;
      return reply(Page.revise(request, yield* random.uuidV4()));
    }
    case "page": {
      const random = yield* SecureRandom.SecureRandom;
      const note = Page.prepare(
        request,
        yield* random.uuidV4(),
        DateTime.formatIso(yield* DateTime.now),
      );
      if (!note.record) return { ...event, error: note.error };
      return { ...reply(note.record), image: note.image };
    }
    case "excerpt":
    case "revise": {
      const random = yield* SecureRandom.SecureRandom;
      const record = Review.build(request, yield* random.uuidV4());
      if (Review.containsCredential(record)) {
        return {
          ...event,
          error: "This selection or note may contain a secret. Exclude it or use private paste.",
        };
      }
      return reply(record);
    }
    case "terminal": {
      if (!request.text.trim())
        return { ...event, error: "Select some terminal output to attach." };
      if (detectPastedSecrets(request.text))
        return {
          ...event,
          error: "The selection may contain a secret. Exclude it or use private paste.",
        };
      const random = yield* SecureRandom.SecureRandom;
      return reply(terminalContextRecord({ ...request, id: yield* random.uuidV4() }));
    }
    case "response": {
      const { threadId, itemId } = request;
      const threads = yield* EnvironmentThreads.EnvironmentThreads;
      const state = Option.getOrNull(
        yield* Stream.runHead(threads.changes({ environmentId, threadId })),
      );
      const data = state?.status === "live" ? Option.getOrNull(state.data) : null;
      const item = data?.visibleTurnItems.find((entry) => entry.sourceItemId === itemId)?.item;
      if (!data || item?.type !== "assistant_message") return unavailable;
      const opening = responseOpening(item.text);
      if (!opening) return unavailable;
      return reply(
        responseContextRecord({
          itemId,
          citation: { version: 1, environmentId, threadId, messageId: item.messageId, ...opening },
          subagents: responseSubagents(data, itemId, (child) =>
            title(child.threadId, child.environmentId),
          ),
        }),
      );
    }
  }
});
