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
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as NetService from "@t3tools/shared/Net";
import * as ConfigProvider from "effect/ConfigProvider";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import * as Schema from "effect/Schema";
import desktop from "../../package.json" with { type: "json" };
import * as DesktopEnvironment from "../app/DesktopEnvironment.ts";
import * as DesktopManagedPolicy from "../app/DesktopManagedPolicy.ts";
import * as DesktopNetworkInterfaces from "../backend/DesktopNetworkInterfaces.ts";
import * as DesktopServerExposure from "../backend/DesktopServerExposure.ts";
import * as DesktopAppSettings from "../settings/DesktopAppSettings.ts";
import type { Clients } from "./clients.ts";

export const prepare = Effect.fn("Armada.network.prepare")(function* (
  homeDirectory: string,
  appPath: string,
  t3Home: string,
  bundled: boolean,
) {
  const env = yield* HostProcess.Environment;
  const environment = DesktopEnvironment.layer({
    dirname: import.meta.dirname,
    homeDirectory,
    appPath,
    platform: yield* HostProcess.Platform,
    processArch: yield* HostProcess.Architecture,
    appVersion: desktop.version,
    isPackaged: bundled,
    resourcesPath: appPath,
    runningUnderArm64Translation: false,
  });
  const services = yield* Layer.build(
    DesktopServerExposure.layer.pipe(
      Layer.provideMerge(
        Layer.mergeAll(
          DesktopAppSettings.layer,
          DesktopManagedPolicy.layer,
          DesktopNetworkInterfaces.layer,
        ),
      ),
      Layer.provide(environment),
      Layer.provide(
        ConfigProvider.layer(
          ConfigProvider.fromEnv({
            env: {
              T3CODE_HOME: t3Home,
              T3CODE_DESKTOP_LAN_HOST: env.T3CODE_DESKTOP_LAN_HOST ?? "",
              T3CODE_DESKTOP_HTTPS_ENDPOINTS: env.T3CODE_DESKTOP_HTTPS_ENDPOINTS ?? "",
            },
          }),
        ),
      ),
    ),
  );
  const exposure = Context.get(services, DesktopServerExposure.DesktopServerExposure);
  const settings = yield* Context.get(services, DesktopAppSettings.DesktopAppSettings).load;
  const net = yield* NetService.NetService;
  const port =
    settings.serverExposureMode === "network-accessible"
      ? yield* net.findAvailablePort(3773, "0.0.0.0")
      : yield* net.reserveLoopbackPort("127.0.0.1");
  yield* exposure.configureFromSettings({ port });
  return exposure;
});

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
