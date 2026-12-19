import { bootstrapRemoteBearerSession } from "@t3tools/client-runtime/authorization";
import {
  Connection,
  ConnectionBlockedError,
  Connectivity,
  PrimaryConnectionRegistration,
  PrimaryConnectionTarget,
  Wakeups,
} from "@t3tools/client-runtime/connection";
import { fetchRemoteEnvironmentDescriptor } from "@t3tools/client-runtime/environment";
import { ClientCapabilities, PlatformConnectionSource } from "@t3tools/client-runtime/platform";
import { ManagedRelay } from "@t3tools/client-runtime/relay";
import * as ClientState from "@t3tools/client-runtime/state/client-state";
import { PullRequestDiffLoader } from "@t3tools/client-runtime/state/pull-requests";
import { ShellSnapshotLoader } from "@t3tools/client-runtime/state/shell";
import {
  BoundedThreadSnapshotLoader,
  ThreadHistoryController,
} from "@t3tools/client-runtime/state/threads";
import type { AuthClientPresentationMetadata } from "@t3tools/contracts";
import { RelayWebClientId } from "@t3tools/contracts/relay";
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import * as Stream from "effect/Stream";
import * as Socket from "effect/socket/Socket";

import type * as Storage from "./storage.ts";

const relay = ManagedRelay.layer({
  relayUrl: "http://relay.invalid",
  clientId: RelayWebClientId,
});

const sshUnavailable = () =>
  Effect.fail(
    new ConnectionBlockedError({
      reason: "unsupported",
      detail: "SSH is unavailable in this build.",
    }),
  );

export const connect = Effect.fn("Armada.connect")(function* (
  httpBaseUrl: string,
  credential: string,
  storage: ReturnType<typeof Storage.layer>,
) {
  const metadata: AuthClientPresentationMetadata = {
    label: "Armada",
    surface: "desktop",
    deviceType: "desktop",
    os: yield* HostProcess.Platform,
  };
  const descriptor = yield* fetchRemoteEnvironmentDescriptor({ httpBaseUrl });
  const access = yield* bootstrapRemoteBearerSession({
    httpBaseUrl,
    credential,
    clientMetadata: metadata,
  });
  const target = new PrimaryConnectionTarget({
    environmentId: descriptor.environmentId,
    label: descriptor.label,
    httpBaseUrl,
    wsBaseUrl: httpBaseUrl.replace(/^http/, "ws"),
  });
  const platform = Layer.mergeAll(
    Socket.layerWebSocketConstructorGlobal,
    relay.pipe(Layer.provideMerge(storage)),
    Layer.succeed(PlatformConnectionSource.PlatformConnectionSource, {
      registrations: Stream.make([new PrimaryConnectionRegistration({ target })]),
    }),
    Layer.succeed(ClientCapabilities.ClientPresentation, { metadata }),
    Layer.succeed(ClientCapabilities.PrimaryEnvironmentAuth, {
      bearerToken: Effect.succeedSome(access.access_token),
    }),
    Layer.succeed(ClientCapabilities.RelayDeviceIdentity, { deviceId: Effect.succeedNone }),
    Layer.succeed(ClientCapabilities.CloudSession, {
      identity: Effect.succeedNone,
      clerkToken: Effect.fail(
        new ConnectionBlockedError({
          reason: "authentication",
          detail: "Sign in to connect to your account.",
        }),
      ),
    }),
    Layer.succeed(ClientCapabilities.SshEnvironmentGateway, {
      provision: sshUnavailable,
      prepare: sshUnavailable,
      disconnect: sshUnavailable,
    }),
    Connectivity.layer({ status: Effect.succeed("unknown"), changes: Stream.empty }),
    Wakeups.layer({ changes: Stream.empty }),
  );
  const layer = ClientState.layer().pipe(
    Layer.provideMerge(
      Layer.mergeAll(
        BoundedThreadSnapshotLoader.layer,
        ShellSnapshotLoader.layer,
        ThreadHistoryController.layer,
        PullRequestDiffLoader.layer,
      ),
    ),
    Layer.provideMerge(Connection.layerWithOptions({ pingInterval: "10 seconds" })),
    Layer.provideMerge(platform),
  );
  return { target, layer };
});
