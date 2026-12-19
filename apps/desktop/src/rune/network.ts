import { managedCapabilityDenial } from "@t3tools/client-runtime/contract-labels";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { awaitAtomResult } from "@t3tools/client-runtime/state/runtime";
import { createEnvironmentSessionAtoms } from "@t3tools/client-runtime/state/session";
import {
  AuthEnvironmentMaintainScope,
  DesktopServerExposureModeSchema,
  type EnvironmentId,
  sessionGrantsScope,
} from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as DesktopServerExposure from "../backend/DesktopServerExposure.ts";
import type { Clients } from "./clients.ts";

const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("read") }),
  Schema.Struct({ type: Schema.Literal("lan"), mode: DesktopServerExposureModeSchema }),
  Schema.Struct({
    type: Schema.Literal("serve"),
    enabled: Schema.Boolean,
    port: Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: 65535 })),
  }),
]);
export const Command = Schema.Struct({ action: Schema.Literal("network"), request: Request });

class NetworkError extends Schema.TaggedError<NetworkError>()("NetworkError", {
  message: Schema.String,
}) {}

export const handle = Effect.fn("Armada.network.handle")(
  function* (
    { runtime, registry, environmentId, server }: Clients,
    primary: EnvironmentId,
    id: number,
    request: typeof Request.Type,
  ) {
    if (environmentId !== primary)
      return yield* new NetworkError({ message: "Choose This computer to manage network access." });
    const access = yield* DesktopServerExposure.DesktopServerExposure;
    const session = yield* awaitAtomResult(
      registry,
      createEnvironmentSessionAtoms(runtime).sessionStateAtom(environmentId),
    ).pipe(Effect.timeout("6 seconds"));
    if (!sessionGrantsScope(session, AuthEnvironmentMaintainScope))
      return yield* new NetworkError({ message: "This client cannot manage the local server." });
    const info = registry.get(server.configValueAtom(environmentId));
    const denial = managedCapabilityDenial(info?.managedPolicy, "remoteClients");
    if (
      (request.type === "lan" && request.mode === "network-accessible") ||
      (request.type === "serve" && request.enabled)
    ) {
      if (!info)
        return yield* new NetworkError({ message: "Wait for the server settings to load." });
      if (denial) return yield* new NetworkError({ message: denial });
    }
    const change =
      request.type === "lan"
        ? yield* access.setMode(request.mode)
        : request.type === "serve"
          ? yield* access.setTailscaleServeEnabled({ enabled: request.enabled, port: request.port })
          : undefined;
    if (change?.requiresRelaunch) return { type: "network", id, relaunch: true };
    const state = yield* access.getState;
    const endpoints = yield* access.getAdvertisedEndpoints;
    return {
      type: "network",
      id,
      data: {
        mode: state.mode,
        serve: state.tailscaleServeEnabled,
        port: state.tailscaleServePort,
        denial,
        addresses: endpoints.map((endpoint) => ({
          label: endpoint.label,
          origin: endpoint.httpBaseUrl,
          status: endpoint.status,
          detail: endpoint.description,
        })),
      },
    };
  },
  (effect, _, __, id) =>
    effect.pipe(
      Effect.catch((cause) =>
        Effect.succeed({
          type: "network",
          id,
          error: thrownErrorMessage(cause) ?? "Could not update network access.",
        }),
      ),
    ),
);
