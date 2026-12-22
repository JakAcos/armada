import {
  ConnectionBlockedError,
  type ConnectionCatalogEntry,
  ConnectionOnboarding,
  EnvironmentRegistry,
  EnvironmentSupervisor,
} from "@t3tools/client-runtime/connection";
import { serverVersionBehind } from "@t3tools/shared/cliRelease";
import desktop from "../../package.json" with { type: "json" };
import { DesktopSsh } from "@t3tools/client-runtime/platform";
import { discoverSshHosts } from "@t3tools/ssh/config";
import { Resume } from "./ssh.ts";
import { Prompts } from "./sshPrompts.ts";
import { EnvironmentId, TrimmedNonEmptyString } from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Queue from "effect/Queue";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import * as SubscriptionRef from "effect/SubscriptionRef";

export const Command = Schema.Struct({
  action: Schema.Literal("connections"),
  request: Schema.Union([
    Schema.Struct({ type: Schema.Literal("resume") }),
    Schema.Struct({ type: Schema.Literal("discoverSsh") }),
    Schema.Struct({ type: Schema.Literal("ssh"), host: TrimmedNonEmptyString }),
    Schema.Struct({
      type: Schema.Literal("answerSsh"),
      id: Schema.Int,
      value: Schema.NullOr(Schema.String),
    }),
    Schema.Struct({ type: Schema.Literal("pair"), pairingUrl: TrimmedNonEmptyString }),
    Schema.Struct({
      type: Schema.Literal("pair"),
      host: TrimmedNonEmptyString,
      pairingCode: TrimmedNonEmptyString,
      expectedEnvironmentId: Schema.optionalKey(EnvironmentId),
    }),
    Schema.Struct({
      type: Schema.Literals(["switch", "retry", "forget"]),
      environmentId: EnvironmentId,
    }),
    Schema.Struct({
      type: Schema.Literals(["enable", "pin"]),
      environmentId: EnvironmentId,
      enabled: Schema.Boolean,
    }),
  ]),
});

export function addressOf(entry: ConnectionCatalogEntry) {
  const profile = Option.getOrNull(entry.profile);
  return profile?._tag === "BearerConnectionProfile"
    ? new URL(profile.httpBaseUrl).host
    : profile?._tag === "SshConnectionProfile"
      ? "SSH · " + profile.target.alias
      : undefined;
}

function describe(entry: ConnectionCatalogEntry) {
  return {
    id: entry.target.environmentId,
    label: entry.target.label,
    enabled: entry.enabled,
    pinned: entry.pinned ?? false,
    outdated: entry.serverUpdateRequired === true,
    primary: entry.target._tag === "PrimaryConnectionTarget",
    address: addressOf(entry),
  };
}

// What the server said about itself when this connection was prepared.
const serverVersion = (
  registry: EnvironmentRegistry.EnvironmentRegistry["Service"],
  environmentId: EnvironmentId,
) =>
  registry
    .run(
      environmentId,
      Effect.flatMap(EnvironmentSupervisor.EnvironmentSupervisor, (supervisor) =>
        SubscriptionRef.get(supervisor.prepared),
      ),
    )
    .pipe(
      Effect.map((prepared) => Option.getOrNull(prepared)?.descriptor?.serverVersion ?? null),
      Effect.orElseSucceed(() => null),
    );

export const observe = Effect.fn("Armada.connections.observe")(function* (
  output: Queue.Enqueue<object>,
) {
  const registry = yield* EnvironmentRegistry.EnvironmentRegistry;
  yield* SubscriptionRef.changes(registry.entries).pipe(
    Stream.switchMap((entries) => {
      const environments = [...entries.values()].map(describe);
      const status = environments.map(({ id }) =>
        registry.stateChanges(id).pipe(
          Stream.mapEffect((state) =>
            (state.phase === "connected" ? serverVersion(registry, id) : Effect.succeed(null)).pipe(
              Effect.map((version) => ({
                type: "environmentStatus",
                environmentId: id,
                phase: state.phase,
                detail: state.lastFailure?.detail,
                serverBehind: version !== null && serverVersionBehind(version, desktop.version),
              })),
            ),
          ),
          Stream.catch(() => Stream.empty),
        ),
      );
      return Stream.concat(
        Stream.make({ type: "environments", environments }),
        Stream.mergeAll(status, { concurrency: "unbounded" }),
      );
    }),
    Stream.runForEach((event) => Queue.offer(output, event)),
  );
});

const unavailable = (detail: string) =>
  new ConnectionBlockedError({ reason: "configuration", detail });

export function resolveSwitch(
  target: Pick<ConnectionCatalogEntry, "enabled" | "unsupportedReason"> | undefined,
) {
  if (!target) return "This environment is no longer registered.";
  if (!target.enabled) return "Reconnect this environment before opening it.";
  return target.unsupportedReason;
}

// A frame already in the pipe at a switch must never be applied to the new machine.
export function addressedTo(
  request: { readonly environmentId?: EnvironmentId },
  active: EnvironmentId,
  primary: EnvironmentId,
) {
  return (request.environmentId ?? primary) === active;
}

export const run = Effect.fn("Armada.connections.run")(function* (
  active: EnvironmentId,
  request: typeof Command.Type.request,
) {
  const registry = yield* EnvironmentRegistry.EnvironmentRegistry;
  if (request.type === "resume") {
    yield* yield* Resume;
    return {};
  }
  if (request.type === "discoverSsh") return { sshHosts: yield* discoverSshHosts({}) };
  if (request.type === "answerSsh") {
    yield* (yield* Prompts).answer(request.id, request.value);
    return {};
  }
  if (request.type === "ssh") {
    const target = yield* Effect.try({
      try: () => DesktopSsh.parseTarget({ host: request.host, username: "", port: "" }),
      catch: (cause) => unavailable(cause instanceof Error ? cause.message : "Invalid SSH target."),
    });
    const onboarding = yield* ConnectionOnboarding.ConnectionOnboarding;
    return { paired: yield* onboarding.registerSsh({ target }) };
  }
  if (request.type === "pair") {
    const onboarding = yield* ConnectionOnboarding.ConnectionOnboarding;
    const paired = yield* onboarding.registerPairing(request);
    return { paired };
  }
  const id = request.environmentId;
  const entry = (yield* SubscriptionRef.get(registry.entries)).get(id);
  if (request.type === "switch") {
    const reason = resolveSwitch(entry);
    if (reason) return yield* unavailable(reason);
    return { selected: id };
  }
  if (request.type === "retry") {
    yield* registry.retryNow(id);
    return {};
  }
  if (!entry || entry.target._tag === "PrimaryConnectionTarget")
    return yield* unavailable("Only remote environments can be managed here.");
  if (request.type === "pin") {
    yield* registry.setPinned(id, request.enabled);
    return {};
  }
  if (id === active) return yield* unavailable("Switch to another environment first.");
  if (request.type === "forget") yield* registry.remove(id);
  else if (request.type === "enable") yield* registry.setEnabled(id, request.enabled);
  return {};
});
