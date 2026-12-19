import {
  ConnectionBlockedError,
  type ConnectionCatalogEntry,
  ConnectionOnboarding,
  EnvironmentRegistry,
} from "@t3tools/client-runtime/connection";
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
    Schema.Struct({ type: Schema.Literal("pair"), pairingUrl: TrimmedNonEmptyString }),
    Schema.Struct({
      type: Schema.Literal("pair"),
      host: TrimmedNonEmptyString,
      pairingCode: TrimmedNonEmptyString,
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

function describe(entry: ConnectionCatalogEntry) {
  const profile = Option.getOrNull(entry.profile);
  return {
    id: entry.target.environmentId,
    label: entry.target.label,
    enabled: entry.enabled,
    pinned: entry.pinned ?? false,
    primary: entry.target._tag === "PrimaryConnectionTarget",
    address:
      profile?._tag === "BearerConnectionProfile" ? new URL(profile.httpBaseUrl).host : undefined,
  };
}

export const observe = Effect.fn("Armada.connections.observe")(function* (
  output: Queue.Enqueue<object>,
) {
  const registry = yield* EnvironmentRegistry.EnvironmentRegistry;
  yield* SubscriptionRef.changes(registry.entries).pipe(
    Stream.switchMap((entries) => {
      const environments = [...entries.values()].map(describe);
      const status = environments.map(({ id }) =>
        registry.stateChanges(id).pipe(
          Stream.map((state) => ({
            type: "environmentStatus",
            environmentId: id,
            phase: state.phase,
            detail: state.lastFailure?.detail,
          })),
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
