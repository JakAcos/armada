import * as HostProcess from "@t3tools/shared/HostProcess";
import * as NetService from "@t3tools/shared/Net";
import { currentDesktopBootstrapToken } from "@t3tools/shared/desktopBootstrapToken";
import * as Clock from "effect/Clock";
import * as Deferred from "effect/Deferred";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Path from "effect/Path";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import * as SecureRandom from "effect/crypto/SecureRandom";

import {
  type BackendReadinessTimeoutError,
  runBackendProcess,
} from "../backend/DesktopBackendProcess.ts";

export class BackendStopped extends Schema.TaggedError<BackendStopped>()("BackendStopped", {
  message: Schema.String,
}) {}

export const prepareBackend = Effect.fn("Armada.prepareBackend")(function* () {
  const path = yield* Path.Path;
  const root = path.resolve(import.meta.dirname, "../../../..");
  const entryPath = path.join(root, "apps/server/src/bin.ts");
  const t3Home = path.join(root, ".t3", "armada");
  const host = "127.0.0.1";
  const port = yield* (yield* NetService.NetService).reserveLoopbackPort(host);
  const httpBaseUrl = new URL("http://" + host + ":" + port);
  const secret = yield* (yield* SecureRandom.SecureRandom).uuidV4().pipe(Effect.orDie);
  const credential = yield* currentDesktopBootstrapToken(secret, yield* Clock.currentTimeMillis);
  const ready = yield* Deferred.make<void, BackendReadinessTimeoutError>();
  const run = runBackendProcess({
    executablePath: yield* HostProcess.ExecutablePath,
    entryPath,
    cwd: root,
    httpBaseUrl,
    args: [
      entryPath,
      "--bootstrap-fd",
      "3",
      "--base-dir",
      t3Home,
      "--port",
      String(port),
      "--mode",
      "desktop",
      "--host",
      host,
      "--no-browser",
      "--auto-bootstrap-project-from-cwd",
    ],
    env: { T3CODE_HOME: t3Home },
    extendEnv: true,
    bootstrap: {
      mode: "desktop",
      noBrowser: true,
      host,
      port,
      t3Home,
      desktopBootstrapSecret: secret,
      desktopBootstrapToken: credential,
      tailscaleServeEnabled: false,
      tailscaleServePort: 443,
      desktopTelemetryFd: 4,
      desktopTelemetryControlFd: 5,
    },
    bootstrapDelivery: "fd3",
    captureOutput: true,
    preflightFailure: Option.none(),
    desktopTelemetryStream: Stream.never,
    onReady: () => Deferred.succeed(ready, undefined).pipe(Effect.asVoid),
    onReadinessFailure: (error) => Deferred.fail(ready, error).pipe(Effect.asVoid),
  }).pipe(
    Effect.flatMap((exit) =>
      Effect.fail(new BackendStopped({ message: "Armada server stopped (" + exit.reason + ")." })),
    ),
  );
  return { run, ready: Deferred.await(ready), httpBaseUrl: httpBaseUrl.origin, credential };
});
