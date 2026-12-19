import { managedUpdatesDenial } from "@t3tools/client-runtime/contract-labels";
import { EnvironmentRegistry } from "@t3tools/client-runtime/connection";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  createOutdatedServerDescriptionCommand,
  createOutdatedServerUpdateCommand,
} from "@t3tools/client-runtime/state/outdatedServerUpdate";
import {
  serverUpdateFailureText,
  serverUpdateStateAtom,
  type ServerUpdateState,
} from "@t3tools/client-runtime/state/server";
import {
  AuthEnvironmentMaintainScope,
  type AuthSessionState,
  EnvironmentId,
  type ServerConfig,
  sessionGrantsScope,
} from "@t3tools/contracts";
import {
  crossesReleaseTrack,
  manualServerUpdateCommand,
  serverVersionBehind,
} from "@t3tools/shared/cliRelease";
import * as Effect from "effect/Effect";
import * as FiberMap from "effect/FiberMap";
import * as Layer from "effect/Layer";
import * as Queue from "effect/Queue";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import * as SubscriptionRef from "effect/SubscriptionRef";
import { Atom, AtomRegistry } from "effect/reactivity";
import desktop from "../../package.json" with { type: "json" };

import type { Clients } from "./clients.ts";

export const Command = Schema.Struct({
  action: Schema.Literal("serverUpdate"),
  request: Schema.Struct({
    type: Schema.Literals(["update", "updateOutdated"]),
    environmentId: EnvironmentId,
  }),
});

interface Offer {
  readonly serverVersion: string;
  readonly targetVersion: string;
  readonly update?: true;
  readonly confirm?: string;
  readonly copy?: { readonly command: string; readonly label: string; readonly hint: string };
  readonly note?: string;
}

class UpdateFailed extends Schema.TaggedError<UpdateFailed>()("UpdateFailed", {
  message: Schema.String,
}) {}

const CROSS_TRACK = "This server is on another release track. Update it on that machine.";

/** The web's update decision (`ServerUpdateAction`), in the same order. */
export function offer(
  config: Pick<ServerConfig, "environment" | "managedPolicy"> | null,
  session: AuthSessionState | null,
  targetVersion: string = desktop.version,
): Offer | null {
  const serverVersion = config?.environment.serverVersion;
  if (!serverVersion || !serverVersionBehind(serverVersion, targetVersion)) return null;
  const base = { serverVersion, targetVersion };
  const capabilities = config.environment.capabilities;
  const selfUpdate = capabilities.serverSelfUpdate ?? null;
  const denial = managedUpdatesDenial(config.managedPolicy);
  if (denial !== undefined) return { ...base, note: denial };
  if (selfUpdate === "desktop-managed" && capabilities.desktopAppUpdate !== true)
    return { ...base, note: "Update the desktop app on that machine to update this server." };
  if (selfUpdate !== null && crossesReleaseTrack(serverVersion, targetVersion))
    return { ...base, note: CROSS_TRACK };
  if (selfUpdate === null) {
    const installation = capabilities.serverInstallation;
    const installs = installation?.kind === "npm-global" || installation?.kind === "t3-launcher";
    return {
      ...base,
      copy: {
        command: manualServerUpdateCommand(targetVersion, installation),
        label: installs ? "Copy update command" : "Copy relaunch command",
        hint: installs
          ? "Run it on that machine, then restart t3 with your usual options."
          : "Stop t3 on that machine, then relaunch with this command using the same subcommand and options. This does not update an installed t3 command.",
      },
    };
  }
  if (!session?.authenticated || !sessionGrantsScope(session, AuthEnvironmentMaintainScope))
    return { ...base, note: "This connection cannot update this server." };
  return {
    ...base,
    update: true,
    ...(selfUpdate === "desktop-managed"
      ? {
          confirm:
            "Update the T3 Code desktop app that runs this server? It will close and relaunch on that machine.",
        }
      : {}),
  };
}

function progress(state: ServerUpdateState) {
  if (state.status === "idle") return { status: "idle" };
  if (state.status === "failed")
    return { status: "failed", message: serverUpdateFailureText(state) };
  return { status: "running", stage: state.stage, targetVersion: state.targetVersion };
}

const failure = (cause: unknown) => thrownErrorMessage(cause) ?? "Server update failed.";

/** The selected environment's offer and progress, while its workspace is open. */
export function make({ server, registry, environmentId, sessionState }: Clients) {
  const config = server.configValueAtom(environmentId);
  const view = Atom.make((get) => ({
    type: "serverVersion",
    environmentId,
    offer: offer(get(config), get(sessionState)),
    progress: progress(get(server.updateStateAtom(environmentId))),
  }));
  const observe = AtomRegistry.toStream(registry, view).pipe(
    Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
  );
  const update = Effect.fn("Armada.serverUpdate.update")(function* (id: number) {
    const current = offer(registry.get(config), registry.get(sessionState));
    if (!current?.update)
      return { type: "serverUpdate", id, environmentId, error: current?.note ?? "Up to date." };
    const input = { environmentId, input: { targetVersion: current.targetVersion } };
    // client-runtime types this command's failure as unknown; it is narrowed right here.
    /* oxlint-disable effecttsgo/any-unknown-in-error-context */
    const result = yield* server.updateServer
      .run(registry, input)
      .pipe(Effect.mapError((cause) => new UpdateFailed({ message: failure(cause) })));
    /* oxlint-enable effecttsgo/any-unknown-in-error-context */
    return { type: "serverUpdate", id, environmentId, updated: result.targetVersion };
  });
  return {
    observe,
    update: (id: number) =>
      Stream.fromEffect(
        update(id).pipe(
          Effect.catch(({ message }) =>
            Effect.succeed({ type: "serverUpdate", id, environmentId, error: message }),
          ),
        ),
      ),
  };
}

type OutdatedServices =
  Parameters<typeof createOutdatedServerUpdateCommand>[0] extends Atom.AtomRuntime<
    infer R,
    infer _E
  >
    ? R
    : never;

/**
 * A host behind the protocol gate cannot be selected, so its update belongs to the session and
 * keeps running across environment switches.
 */
export const outdated = Effect.fn("Armada.serverUpdate.outdated")(function* (
  output: Queue.Enqueue<object>,
) {
  const context = yield* Effect.context<OutdatedServices>();
  const environments = yield* EnvironmentRegistry.EnvironmentRegistry;
  const runtime = Atom.runtime(Layer.succeedContext(context));
  const command = createOutdatedServerUpdateCommand(runtime);
  const describe = createOutdatedServerDescriptionCommand(runtime);
  const registry = yield* Effect.acquireRelease(
    Effect.sync(() => AtomRegistry.make()),
    (registry) => Effect.sync(() => registry.dispose()),
  );
  const running = yield* FiberMap.make<EnvironmentId, void, never>();
  const send = (event: object) => Queue.offer(output, event);
  const run = Effect.fn("Armada.serverUpdate.runOutdated")(function* (
    id: number,
    environmentId: EnvironmentId,
  ) {
    const entry = (yield* SubscriptionRef.get(environments.entries)).get(environmentId);
    if (entry?.serverUpdateRequired !== true)
      return { error: "This server no longer needs an update to connect." };
    const descriptor = yield* describe.run(registry, environmentId);
    if (crossesReleaseTrack(descriptor.serverVersion, desktop.version))
      return { error: CROSS_TRACK };
    const state = serverUpdateStateAtom(environmentId);
    const watch = AtomRegistry.toStream(registry, state).pipe(
      Stream.runForEach((value) =>
        send({ type: "serverUpdate", environmentId, progress: progress(value) }),
      ),
    );
    const result = yield* command
      .run(registry, {
        environmentId,
        input: { targetVersion: desktop.version },
        fromVersion: descriptor.serverVersion,
      })
      .pipe(Effect.raceFirst(Effect.andThen(watch, Effect.never)));
    return { updated: result.targetVersion };
  });
  return Effect.fn("Armada.serverUpdate.startOutdated")(function* (
    id: number,
    environmentId: EnvironmentId,
  ) {
    if (yield* FiberMap.has(running, environmentId)) {
      yield* send({ type: "serverUpdate", id, environmentId, error: "Already updating." });
      return;
    }
    yield* run(id, environmentId).pipe(
      Effect.catch((cause) => Effect.succeed({ error: failure(cause) })),
      Effect.flatMap((result) =>
        Effect.andThen(
          send({
            type: "serverUpdate",
            environmentId,
            progress: progress(registry.get(serverUpdateStateAtom(environmentId))),
          }),
          send({ type: "serverUpdate", id, environmentId, ...result }),
        ),
      ),
      FiberMap.run(running, environmentId),
    );
  });
});
