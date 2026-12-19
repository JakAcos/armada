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
import { DpopProof, ManagedRelay } from "@t3tools/client-runtime/relay";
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
import { DpopPublicJwk } from "@t3tools/shared/dpopCommon";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import * as Socket from "effect/socket/Socket";

import * as Storage from "./storage.ts";

const decodeJwk = Schema.decodeUnknownEffect(DpopPublicJwk);
const sessionSigner = DpopProof.layerSigner({
  keyStore: "memory",
  loadOrCreateKey: Effect.gen(function* () {
    const { pair, jwk } = yield* Effect.tryPromise({
      try: async () => {
        const pair = await crypto.subtle.generateKey(
          { name: "ECDSA", namedCurve: "P-256" },
          false,
          ["sign", "verify"],
        );
        return { pair, jwk: await crypto.subtle.exportKey("jwk", pair.publicKey) };
      },
      catch: (cause) =>
        new DpopProof.DpopProofError({ message: "Could not create a session key.", cause }),
    });
    return {
      publicJwk: yield* decodeJwk(jwk),
      sign: (input: Uint8Array) =>
        Effect.tryPromise({
          try: async () =>
            new Uint8Array(
              await crypto.subtle.sign(
                { name: "ECDSA", hash: "SHA-256" },
                pair.privateKey,
                new Uint8Array(input),
              ),
            ),
          catch: (cause) =>
            new DpopProof.DpopProofError({ message: "Could not sign the request.", cause }),
        }),
    };
  }),
});

const relay = ManagedRelay.layer({
  relayUrl: "http://relay.invalid",
  clientId: RelayWebClientId,
}).pipe(Layer.provideMerge(sessionSigner));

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
    Storage.layer,
    Socket.layerWebSocketConstructorGlobal,
    relay,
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
