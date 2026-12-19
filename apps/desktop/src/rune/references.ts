import {
  responseContextRecord,
  responseOpening,
  responseSubagents,
  terminalContextRecord,
} from "@t3tools/client-runtime/composer-context-records";
import { EnvironmentRegistry } from "@t3tools/client-runtime/connection";
import { detectPastedSecrets } from "@t3tools/client-runtime/secret-request";
import { EnvironmentThreads } from "@t3tools/client-runtime/state/threads";
import {
  ComposerContextRecord,
  EnvironmentId,
  NonNegativeInt,
  ThreadId,
  TrimmedNonEmptyString,
  TurnItemId,
} from "@t3tools/contracts";
import {
  environmentContextRecord,
  threadContextRecord,
} from "@t3tools/shared/composerContextReferences";
import * as SecureRandom from "effect/crypto/SecureRandom";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import * as SubscriptionRef from "effect/SubscriptionRef";
import type { Clients } from "./clients.ts";
import { label } from "./composerContext.ts";

export const Command = Schema.Struct({
  action: Schema.Literal("reference"),
  request: Schema.Union([
    Schema.Struct({
      kind: Schema.Literal("terminal"),
      terminalId: TrimmedNonEmptyString,
      terminalLabel: TrimmedNonEmptyString,
      lineStart: NonNegativeInt,
      lineEnd: NonNegativeInt,
      text: Schema.String,
    }),
    Schema.Struct({ kind: Schema.Literal("response"), threadId: ThreadId, itemId: TurnItemId }),
    Schema.Struct({ kind: Schema.Literal("thread"), threadId: ThreadId }),
    Schema.Struct({ kind: Schema.Literal("environment"), environmentId: EnvironmentId }),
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
    case "thread": {
      const { threadId } = request;
      const name = title(threadId);
      return name === undefined
        ? unavailable
        : reply(threadContextRecord({ environmentId, threadId }, name));
    }
    case "environment": {
      const environments = yield* EnvironmentRegistry.EnvironmentRegistry;
      const entry = (yield* SubscriptionRef.get(environments.entries)).get(request.environmentId);
      return entry?.enabled
        ? reply(environmentContextRecord(request.environmentId, entry.target.label))
        : unavailable;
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
