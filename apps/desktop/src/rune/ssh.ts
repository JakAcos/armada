import {
  bootstrapRemoteBearerSession,
  fetchRemoteSessionState,
} from "@t3tools/client-runtime/authorization";
import {
  ConnectionBlockedError,
  ConnectionTransientError,
  mapRemoteEnvironmentError,
  Wakeups,
} from "@t3tools/client-runtime/connection";
import { fetchRemoteEnvironmentDescriptor } from "@t3tools/client-runtime/environment";
import { ClientCapabilities, DesktopSsh } from "@t3tools/client-runtime/platform";
import type { AuthClientPresentationMetadata } from "@t3tools/contracts";
import * as HostProcess from "@t3tools/shared/HostProcess";
import { SshPasswordPrompt } from "@t3tools/ssh/auth";
import { SshEnvironmentManager } from "@t3tools/ssh/tunnel";
import * as Context from "effect/Context";
import * as PubSub from "effect/PubSub";
import * as Stream from "effect/Stream";
import * as SecureRandom from "effect/crypto/SecureRandom";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as Layer from "effect/Layer";
import * as Option from "effect/Option";
import * as Path from "effect/Path";
import type * as Queue from "effect/Queue";
import { mSource } from "gt-i18n";
import desktop from "../../package.json" with { type: "json" };
import type {
  DesktopSshEnvironmentOperationError,
  DesktopSshEnvironmentRuntimeServices,
} from "../ssh/DesktopSshEnvironment.ts";
import { readOrCreateLauncherId, resolveDesktopSshCliRunner } from "../ssh/launcher.ts";
import * as Prompts from "./sshPrompts.ts";

function failure(error: DesktopSshEnvironmentOperationError) {
  if (error._tag === "SshPasswordPromptError")
    return new ConnectionBlockedError({ reason: "authentication", detail: error.message });
  if (error._tag === "SshInvalidTargetError")
    return new ConnectionBlockedError({ reason: "configuration", detail: error.message });
  return new ConnectionTransientError({ reason: "remote-unavailable", detail: error.message });
}

const gateway = Effect.fn("Armada.ssh.gateway")(function* (
  metadata: AuthClientPresentationMetadata,
) {
  const manager = yield* SshEnvironmentManager;
  const prompts = yield* Prompts.Prompts;
  const runtime = yield* Effect.context<DesktopSshEnvironmentRuntimeServices>();
  const auth = SshPasswordPrompt.of({ isAvailable: true, request: prompts.request });
  const transport: DesktopSsh.Transport = {
    version: desktop.version,
    resolve: Effect.succeed(mSource),
    ensure: (target, issuePairingToken, claimTunnel) =>
      manager
        .ensureEnvironment(target, { issuePairingToken, claimTunnel })
        .pipe(
          Effect.provideService(SshPasswordPrompt, auth),
          Effect.provide(runtime),
          Effect.mapError(failure),
        ),
    finishClaim: manager.finishTunnelClaim,
    describe: (httpBaseUrl) =>
      fetchRemoteEnvironmentDescriptor({ httpBaseUrl }).pipe(
        Effect.provide(runtime),
        Effect.mapError((error) => mapRemoteEnvironmentError(error, "ssh")),
      ),
    pair: (httpBaseUrl, credential) =>
      bootstrapRemoteBearerSession({ httpBaseUrl, credential, clientMetadata: metadata }).pipe(
        Effect.provide(runtime),
        Effect.mapError((error) => mapRemoteEnvironmentError(error, "ssh")),
      ),
    session: (httpBaseUrl, bearerToken) =>
      fetchRemoteSessionState({ httpBaseUrl, bearerToken }).pipe(
        Effect.provide(runtime),
        Effect.mapError((error) => mapRemoteEnvironmentError(error, "ssh")),
      ),
  };
  return ClientCapabilities.SshEnvironmentGateway.of({
    provision: Effect.fn("Armada.ssh.provision")((target, expected) =>
      DesktopSsh.provision(transport, target, expected, true),
    ),
    prepare: Effect.fn("Armada.ssh.prepare")((input) => DesktopSsh.prepare(transport, input)),
    disconnect: Effect.fn("Armada.ssh.disconnect")((target) =>
      manager
        .disconnectEnvironment(target)
        .pipe(
          Effect.provideService(SshPasswordPrompt, auth),
          Effect.provide(runtime),
          Effect.mapError(failure),
        ),
    ),
  });
});

export class Resume extends Context.Service<Resume, Effect.Effect<void>>()(
  "@t3tools/desktop/rune/ssh/Resume",
) {}

export const layer = (
  options: { readonly t3Home: string; readonly bundled: boolean },
  output: Queue.Enqueue<object>,
  metadata: AuthClientPresentationMetadata,
) =>
  Layer.unwrap(
    Effect.gen(function* () {
      const env = yield* HostProcess.Environment;
      const path = yield* Path.Path;
      const runner = resolveDesktopSshCliRunner(
        {
          appVersion: desktop.version,
          isDevelopment: !options.bundled,
          devRemoteT3ServerEntryPath: Option.fromNullishOr(
            env.T3CODE_DEV_REMOTE_T3_SERVER_ENTRY_PATH?.trim(),
          ),
        },
        env,
      );
      const launcherId = yield* Effect.cached(
        readOrCreateLauncherId(path.join(options.t3Home, "userdata", "ssh-launcher-id")).pipe(
          Effect.provide(
            yield* Effect.context<FileSystem.FileSystem | SecureRandom.SecureRandom>(),
          ),
        ),
      );
      const wakeups = yield* PubSub.sliding<Wakeups.ConnectionWakeup>(1);
      return Layer.mergeAll(
        Layer.effect(ClientCapabilities.SshEnvironmentGateway, gateway(metadata)),
        Wakeups.layer({ changes: Stream.fromPubSub(wakeups) }),
        Layer.effect(
          Resume,
          Effect.map(SshEnvironmentManager, (manager) =>
            manager.markTunnelsUnverified.pipe(
              Effect.andThen(PubSub.publish(wakeups, "application-active-long")),
              Effect.asVoid,
            ),
          ),
        ),
      ).pipe(
        Layer.provide(
          SshEnvironmentManager.layer({
            resolveLauncherId: launcherId,
            resolveCliRunner: Effect.succeed({ ...runner, disableTelemetry: true }),
          }),
        ),
        Layer.provideMerge(Layer.effect(Prompts.Prompts, Prompts.make(output))),
      );
    }),
  );
