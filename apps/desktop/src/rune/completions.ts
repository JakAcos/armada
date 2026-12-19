import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  getProviderSkillsForSlashMenu,
  providerSkillHasFile,
  providerSkillInstructions,
  resolveProviderSkillsForCwd,
} from "@t3tools/client-runtime/providerSkills";
import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import {
  ThreadId,
  ProviderInstanceId,
  TrimmedNonEmptyString,
  WS_METHODS,
} from "@t3tools/contracts";
import { serializeComposerFileLink } from "@t3tools/shared/composerTrigger";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import type { Clients } from "./clients.ts";
import { choices } from "./referenceChoices.ts";

export const Command = Schema.Struct({
  action: Schema.Literal("complete"),
  cwd: TrimmedNonEmptyString,
  request: Schema.Union([
    Schema.Struct({
      type: Schema.Literal("paths"),
      query: Schema.String,
      threadId: Schema.optionalKey(Schema.NullOr(ThreadId)),
    }),
    Schema.Struct({
      type: Schema.Literal("skill"),
      instanceId: ProviderInstanceId,
      name: TrimmedNonEmptyString,
    }),
  ]),
});

const resolve = Effect.fn("Armada.completions.resolve")(function* (
  clients: Clients,
  { cwd, request }: typeof Command.Type,
) {
  const { server, registry, environmentId } = clients;
  if (request.type === "paths") {
    yield* Effect.sleep("100 millis");
    const [references, files] = yield* Effect.all(
      [
        choices(clients, request.query, request.threadId ?? null),
        runEnvironmentRpcCommand(environmentId, WS_METHODS.projectsSearchEntries, {
          cwd,
          query: request.query,
          limit: 12,
        }).pipe(
          Effect.map((result) =>
            result.entries.map((entry) => ({
              insert: serializeComposerFileLink(entry.path),
              label: entry.path,
              description: entry.kind,
            })),
          ),
          Effect.orElseSucceed(() => []),
        ),
      ],
      { concurrency: 2 },
    );
    return { entries: [...references, ...files] };
  }
  const provider = registry
    .get(server.providersValueAtom(environmentId))
    ?.find((p) => p.enabled && p.instanceId === request.instanceId);
  const skill =
    provider &&
    getProviderSkillsForSlashMenu(resolveProviderSkillsForCwd(provider, cwd), true).find(
      (s) => s.name === request.name,
    );
  if (!skill || !providerSkillHasFile(skill))
    return { error: "This skill has no readable file in this workspace." };
  const file = yield* runEnvironmentRpcCommand(environmentId, WS_METHODS.projectsReadFile, {
    cwd,
    relativePath: skill.path,
  });
  const text = providerSkillInstructions(file);
  return text ? { text } : { error: "This skill is missing, empty or too large to insert." };
});

export const handle = Effect.fn("Armada.completions.handle")(function* (
  clients: Clients,
  id: number,
  command: typeof Command.Type,
) {
  return yield* resolve(clients, command).pipe(
    Effect.match({
      onSuccess: (result) => ({ type: "completion", id, ...result }),
      onFailure: (cause) => ({
        type: "completion",
        id,
        error: thrownErrorMessage(cause) ?? "Could not read suggestions from this workspace.",
      }),
    }),
  );
});
