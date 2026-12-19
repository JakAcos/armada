import { EnvironmentRegistry } from "@t3tools/client-runtime/connection";
import type { EnvironmentId } from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import { Atom, AtomRegistry } from "effect/reactivity";

export const makeClients = Effect.fn("Armada.makeClients")(function* (
  environmentId: EnvironmentId,
) {
  const environments = yield* EnvironmentRegistry.EnvironmentRegistry;
  const runtime = Atom.runtime(
    Layer.succeed(EnvironmentRegistry.EnvironmentRegistry, environments),
  );
  const registry = yield* Effect.acquireRelease(
    Effect.sync(() => AtomRegistry.make()),
    (registry) => Effect.sync(() => registry.dispose()),
  );
  return { runtime, registry, environmentId };
});

export type Clients = Effect.Success<ReturnType<typeof makeClients>>;
