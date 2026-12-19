import {
  configuredSecretSources,
  detectPastedSecrets,
  pastedSecretReference,
  pastedSecretReferenceFiles,
  secretRequestAnswerInput,
  secretRequestDisplay,
  secretRequestFailureMessage,
  secretRequestInputs,
  secretRequestLink,
  secretRequestPrivacyLabel,
  secretRequestPrivacyNote,
  type SecretRequestItem,
} from "@t3tools/client-runtime/secret-request";
import { EnvironmentThreads } from "@t3tools/client-runtime/state/threads";
import {
  type OrchestrationV2ProjectedTurnItem,
  type ServerConfig,
  ThreadId,
  TurnItemId,
} from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import type { Clients } from "./clients.ts";

const Answer = Schema.Struct({
  type: Schema.Literal("answer"),
  threadId: ThreadId,
  itemId: TurnItemId,
  reply: Schema.Union([
    Schema.Struct({ type: Schema.Literal("decline") }),
    Schema.Struct({
      type: Schema.Literal("save"),
      values: Schema.Record(Schema.String, Schema.String),
    }),
    Schema.Struct({
      type: Schema.Literal("reference"),
      source: Schema.String,
      reference: Schema.String,
    }),
  ]),
});
const Paste = Schema.Struct({
  type: Schema.Literal("store"),
  threadId: ThreadId,
  text: Schema.String,
  draft: Schema.String,
  keys: Schema.Array(Schema.Struct({ index: Schema.Int, name: Schema.String })),
});

export const Command = Schema.Struct({
  action: Schema.Literal("privateInput"),
  request: Schema.Union([
    Answer,
    Paste,
    Schema.Struct({ type: Schema.Literal("inspect"), text: Schema.String, draft: Schema.String }),
  ]),
});

export function card(
  item: SecretRequestItem,
  visibility: OrchestrationV2ProjectedTurnItem["visibility"],
) {
  const display = secretRequestDisplay(item, visibility);
  return {
    text: item.label,
    detail: item.reason,
    status: display.kind === "pending" ? secretRequestPrivacyLabel(item) : display.label,
    secret:
      display.kind === "pending"
        ? {
            fields: secretRequestInputs(item),
            reference: item.fields === undefined,
            note: secretRequestPrivacyNote(item),
            link: secretRequestLink(item),
          }
        : undefined,
  };
}

function sources(config: ServerConfig | null) {
  return config?.secretRequestReferences === true
    ? configuredSecretSources(config.settings.secretProviders)
    : [];
}

export function references(config: ServerConfig | null) {
  return sources(config).map(({ id, label, referencePlaceholder }) => ({
    id,
    label,
    placeholder: referencePlaceholder,
  }));
}

const answer = Effect.fn("Armada.privateInput.answer")(function* (
  { environmentId, registry, server }: Clients,
  { threadId, itemId, reply }: typeof Answer.Type,
) {
  const threads = yield* EnvironmentThreads.EnvironmentThreads;
  const snapshot = yield* Stream.runHead(threads.changes({ environmentId, threadId }));
  const current = Option.getOrNull(snapshot);
  const row =
    current?.status === "live" && Option.isSome(current.data)
      ? current.data.value.visibleTurnItems.find((entry) => entry.sourceItemId === itemId)
      : undefined;
  const item = row?.item;
  if (
    row?.visibility !== "local" ||
    item?.threadId !== threadId ||
    item.type !== "secret_request" ||
    item.secretStatus !== "pending"
  )
    return { error: "This private request is no longer available." };
  const source =
    reply.type === "reference"
      ? sources(registry.get(server.configValueAtom(environmentId))).find(
          (entry) => entry.id === reply.source,
        )
      : undefined;
  if (reply.type === "reference" && !source)
    return { error: "This secret source is no longer available." };
  const input =
    reply.type === "reference"
      ? source && secretRequestAnswerInput(item, { ...reply, source })
      : secretRequestAnswerInput(item, reply);
  if (!input) return { error: source?.invalidReferenceMessage ?? "Complete the required fields." };
  return yield* server.answerSecretRequest.run(registry, { environmentId, input }).pipe(
    Effect.match({
      onSuccess: () => ({}),
      onFailure: (failure) => ({ error: secretRequestFailureMessage(failure) }),
    }),
  );
});

export function inspect(text: string, draft: string) {
  const paste = detectPastedSecrets(text);
  if (!paste) return { names: [] };
  const key = paste.secrets.length === 1 && !paste.text ? paste.secrets[0]?.value : undefined;
  // The native form already holds the clipboard. Give it UTF-8 boundaries, never a second copy.
  const start = key ? Buffer.byteLength(text.slice(0, text.indexOf(key))) : 0;
  return {
    names: paste.secrets.map((key) => key.name),
    remaining: paste.text,
    reserved: pastedSecretReferenceFiles(draft).map((ref) => ref.name),
    ...(key ? { single: [start, start + Buffer.byteLength(key)] } : {}),
  };
}

const store = Effect.fn("Armada.privateInput.store")(function* (
  { registry, server, environmentId }: Clients,
  request: typeof Paste.Type,
) {
  if (registry.get(server.configValueAtom(environmentId))?.pastedSecretFiles !== true)
    return { error: "This server cannot store pasted keys." };
  const paste = detectPastedSecrets(request.text);
  const names = new Set(pastedSecretReferenceFiles(request.draft).map((ref) => ref.name));
  const selected = new Map<number, { name: string; value: string }>();
  for (const { index, name } of request.keys) {
    const key = paste?.secrets[index];
    if (
      !key ||
      selected.has(index) ||
      !/^[A-Za-z_][A-Za-z0-9_]{0,63}$/.test(name) ||
      names.has(name)
    )
      return { error: "Give each key a unique environment variable name." };
    selected.set(index, { name, value: key.value });
    names.add(name);
  }
  const references: string[] = [];
  for (const { name, value } of selected.values()) {
    const result = yield* server.storePastedSecret
      .run(registry, {
        environmentId,
        input: { threadId: request.threadId, value },
      })
      .pipe(Effect.option);
    if (Option.isNone(result)) return { references, error: "Could not store all keys. Try again." };
    references.push(pastedSecretReference(name, result.value.file));
  }
  return { references };
});

export const handle = Effect.fn("Armada.privateInput")(
  function* (clients: Clients, id: number, request: (typeof Command.Type)["request"]) {
    const reply = (data: object) => ({ type: "privateInput", id, ...data });
    switch (request.type) {
      case "inspect":
        return reply(inspect(request.text, request.draft));
      case "store":
        return reply(yield* store(clients, request));
      case "answer":
        return reply(yield* answer(clients, request));
    }
  },
  (effect, _clients, id) =>
    Effect.catchCause(effect, () =>
      Effect.succeed({
        type: "privateInput",
        id,
        error: "Could not complete this private request.",
      }),
    ),
);
