import {
  matchComposerEnvironmentItems,
  matchComposerProjectItems,
  matchComposerThreadItems,
} from "@t3tools/client-runtime/composerThreadItems";
import { EnvironmentRegistry } from "@t3tools/client-runtime/connection";
import { linkedEnvironmentNames } from "@t3tools/client-runtime/link-request";
import { threadKey } from "@t3tools/client-runtime/state/entities";
import { presentThreadShell, scopeProject } from "@t3tools/client-runtime/state/models";
import { isScratchProject } from "@t3tools/client-runtime/state/projects";
import { hiddenThreadKeys } from "@t3tools/client-runtime/state/threads";
import {
  resolveEnvironmentMachineKind,
  type EnvironmentId,
  type ThreadId,
} from "@t3tools/contracts";
import {
  environmentContextRecord,
  threadContextRecord,
  threadContextsOutsideEnvironment,
} from "@t3tools/shared/composerContextReferences";
import { serializeComposerFileLink } from "@t3tools/shared/composerTrigger";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import { AtomRegistry } from "effect/reactivity";
import * as SubscriptionRef from "effect/SubscriptionRef";
import type { Clients } from "./clients.ts";
import { InvalidContext, type Message } from "./composerContext.ts";

const links = Effect.fn("Armada.referenceChoices.links")(function* ({
  environmentId,
  canListPeers,
  peers,
  registry,
}: Clients) {
  if (!registry.get(canListPeers)) return [];
  const value = yield* AtomRegistry.getResult(
    registry,
    peers.list({ environmentId, input: {} }),
  ).pipe(Effect.orElseSucceed(() => undefined));
  return value?.links ?? [];
});

export const check = Effect.fn("Armada.referenceChoices.check")(function* (
  clients: Clients,
  message: Message,
) {
  const records = message.context?.records;
  if (
    !records?.some(
      (r) => r.kind === "thread" && "threadId" in r && r.environmentId !== clients.environmentId,
    )
  )
    return;
  const linkedEnvironments = linkedEnvironmentNames({
    links: yield* links(clients),
    environments: [],
  });
  const missing = threadContextsOutsideEnvironment({
    text: message.text,
    records,
    environmentId: clients.environmentId,
    linkedEnvironments,
  });
  if (missing.length)
    return yield* new InvalidContext({
      message: "Link the machine that owns the attached thread or remove its reference.",
    });
});

export const choices = Effect.fn("Armada.referenceChoices.choices")(function* (
  clients: Clients,
  query: string,
  excludeThreadId: ThreadId | null,
) {
  if (!query.trim()) return [];
  const { registry, server, environmentId, threadOpens, shells } = clients;
  const catalog = yield* EnvironmentRegistry.EnvironmentRegistry;
  const entries = yield* SubscriptionRef.get(catalog.entries);
  const environments = [...entries.values()]
    .filter((entry) => entry.enabled)
    .map(({ target }) => ({
      environmentId: target.environmentId,
      label: target.label,
      machine: resolveEnvironmentMachineKind(
        registry.get(server.configValueAtom(target.environmentId)),
      ),
    }));
  const linkedEnvironments = linkedEnvironmentNames({ links: yield* links(clients), environments });
  const common = { query, environmentId, linkedEnvironments };
  const machines = matchComposerEnvironmentItems({ ...common, environments });
  const snapshot = (host: EnvironmentId) =>
    Option.getOrNull(registry.get(shells.stateValueAtom(host)).snapshot);
  const scratch = registry.get(server.configValueAtom(environmentId))?.scratchWorkspaceRoot;
  const projects = matchComposerProjectItems({
    ...common,
    projects:
      snapshot(environmentId)
        ?.projects.filter((row) => !isScratchProject(row, scratch))
        .map((row) => scopeProject(environmentId, row)) ?? [],
  });
  const sources = [environmentId, ...linkedEnvironments.keys()].flatMap((host) => {
    if (host !== environmentId && !entries.get(host)?.enabled) return [];
    const data = snapshot(host);
    return data
      ? [
          {
            environmentId: host,
            threads: data.threads,
            hiddenTags: registry.get(server.hiddenThreadTagsAtom(host)),
          },
        ]
      : [];
  });
  const hidden = hiddenThreadKeys(sources);
  const threads = matchComposerThreadItems({
    ...common,
    excludeThreadId,
    now: DateTime.toEpochMillis(yield* DateTime.now),
    threadOpens,
    shells: sources.flatMap((source) =>
      source.threads
        .filter(
          (row) =>
            !hidden.has(threadKey({ environmentId: source.environmentId, threadId: row.id })),
        )
        .map((row) => presentThreadShell(source.environmentId, row)),
    ),
  });
  return [
    ...machines.map((item) => ({
      insert: item.id,
      label: item.label,
      description: item.description,
      record: environmentContextRecord(item.environmentId, item.label),
    })),
    ...threads.map((item) => ({
      insert: item.id,
      label: item.label,
      description: item.description,
      record: threadContextRecord(item.thread, item.label),
    })),
    ...projects.map((item) => ({
      insert: serializeComposerFileLink(item.path),
      label: item.label,
      description: item.description,
    })),
  ];
});
