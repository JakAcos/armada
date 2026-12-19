import * as HostProcess from "@t3tools/shared/HostProcess";
import * as CarryOver from "./carryOver.ts";
import * as Desktop from "./desktop.ts";
import { backendChildEnvPatch } from "../backend/backendEnvironment.ts";
import { currentDesktopBootstrapToken } from "@t3tools/shared/desktopBootstrapToken";
import * as Clock from "effect/Clock";
import * as Deferred from "effect/Deferred";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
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
  const args = yield* HostProcess.Arguments;
  const bundled = args[2] === "--bundled";
  const root = bundled ? import.meta.dirname : path.resolve(import.meta.dirname, "../../../..");
  const entryPath = path.join(root, bundled ? "server/bin.mjs" : "apps/server/src/bin.ts");
  const home = yield* HostProcess.HomeDirectory;
  const env = yield* HostProcess.Environment;
  const profile = env.ARMADA_HOME?.trim();
  if (profile && !path.isAbsolute(profile)) {
    return yield* new BackendStopped({ message: "ARMADA_HOME must be an absolute path." });
  }
  const t3Home =
    profile || (bundled ? path.join(home, ".armada") : path.join(root, ".t3", "armada"));
  // Runs before the server starts: the copy replaces the database the server would open.
  const carryOver = yield* CarryOver.prepare(
    { home, armadaHome: t3Home, bootstrapRoot: bundled ? undefined : root },
    args.includes("--carry-over"),
  );
  const { exposure, cli, launcher } = yield* Desktop.prepare(
    home,
    root,
    t3Home,
    bundled,
    entryPath,
  );
  const {
    bindHost: host,
    port,
    httpBaseUrl,
    tailscaleServeEnabled,
    tailscaleServePort,
  } = yield* exposure.backendConfig;
  const client = path.join(root, bundled ? "server/client/index.html" : "apps/web/dist/index.html");
  const secret = yield* (yield* SecureRandom.SecureRandom).uuidV4().pipe(Effect.orDie);
  const credential = yield* currentDesktopBootstrapToken(secret, yield* Clock.currentTimeMillis);
  const ready = yield* Deferred.make<void, BackendReadinessTimeoutError>();
  const run = runBackendProcess({
    executablePath: yield* HostProcess.ExecutablePath,
    entryPath,
    cwd: bundled ? home : root,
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
      ...(bundled ? [] : ["--auto-bootstrap-project-from-cwd"]),
    ],
    env: {
      ...backendChildEnvPatch(),
      T3CODE_HOME: t3Home,
      T3CODE_TELEMETRY_ENABLED: "false",
      T3CODE_CLI_PATH: Option.getOrUndefined(launcher),
      ...(bundled ? { T3CODE_AUTO_BOOTSTRAP_PROJECT_FROM_CWD: "false" } : {}),
    },
    extendEnv: true,
    bootstrap: {
      mode: "desktop",
      noBrowser: true,
      host,
      port,
      t3Home,
      desktopBootstrapSecret: secret,
      desktopBootstrapToken: credential,
      tailscaleServeEnabled,
      tailscaleServePort,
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
  // A development redirect would forward the browser's one-time credential to a different origin.
  const webClient =
    !env.VITE_DEV_SERVER_URL && (yield* (yield* FileSystem.FileSystem).exists(client));
  return {
    run,
    exposure,
    cli,
    t3Home,
    bundled,
    ready: Deferred.await(ready),
    httpBaseUrl: httpBaseUrl.origin,
    webOrigin: webClient ? httpBaseUrl.origin : undefined,
    credential,
    carryOver,
  };
});
