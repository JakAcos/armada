import * as NodeCrypto from "@effect/platform-node/NodeCrypto";
import * as NodeRuntime from "@effect/platform-node/NodeRuntime";
import * as NodeServices from "@effect/platform-node/NodeServices";
import { layerRemoteHttpClient } from "@t3tools/client-runtime/rpc";
import { EnvironmentId } from "@t3tools/contracts";
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as NetService from "@t3tools/shared/Net";
import * as Cause from "effect/Cause";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import * as Logger from "effect/Logger";
import * as Schema from "effect/Schema";
import * as Queue from "effect/Queue";
import * as Stdio from "effect/Stdio";
import * as Stream from "effect/Stream";
import { initializeGT } from "gt-i18n";

import { BackendStopped, prepareBackend } from "./backend.ts";
import { connect } from "./platform.ts";
import * as Activation from "./activation.ts";
import { serve } from "./windows.ts";
import { session } from "./session.ts";
import * as Storage from "./storage.ts";

await initializeGT({ defaultLocale: "en" });

const readBootstrap = Schema.decodeUnknownEffect(
  Schema.fromJsonString(
    Schema.Struct({
      document: Schema.NullOr(Schema.String),
      environmentId: Schema.NullOr(EnvironmentId),
    }),
  ),
);
const isStopped = Schema.is(BackendStopped);
const encode = Schema.encodeEffect(Schema.fromJsonString(Schema.Unknown));
const line = (value: object) => encode(value).pipe(Effect.map((text) => text + "\n"));

const main = Effect.gen(function* () {
  const stdio = yield* Stdio.Stdio;
  const input = yield* Queue.bounded<string>(64);
  const output = yield* Queue.bounded<object>(64);
  const backend = yield* prepareBackend();
  yield* Queue.offer(output, backend.carryOver);
  const native = (yield* HostProcess.Arguments).includes("--native");
  const runClient = Effect.gen(function* () {
    yield* backend.ready;
    const initial = native ? yield* readBootstrap(yield* Queue.take(input)) : undefined;
    const { target, layer } = yield* connect(
      backend,
      output,
      Storage.layer(initial?.document ?? undefined, output),
    );
    return yield* Effect.gen(function* () {
      const launcher = native
        ? yield* Activation.listen(backend.t3Home, target.environmentId, output)
        : undefined;
      return yield* serve(
        input,
        output,
        initial?.environmentId,
        (commands, events, environmentId, popout) =>
          session(target, commands, events, backend.webOrigin, environmentId, popout),
        launcher,
      );
    }).pipe(Effect.provide(layer));
  });
  // EOF also cancels a server that is still starting up.
  yield* Effect.raceAllFirst([
    backend.run,
    runClient,
    stdio.stdin.pipe(
      Stream.decodeText(),
      Stream.splitLines,
      Stream.runForEach((line) => Queue.offer(input, line)),
    ),
    Stream.fromQueue(output).pipe(
      Stream.mapEffect(line),
      Stream.run(stdio.stdout({ endOnDone: false })),
    ),
  ]);
});

NodeRuntime.runMain(
  main.pipe(
    Effect.scoped,
    Effect.tapCause((cause) =>
      Effect.gen(function* () {
        if (Cause.hasInterruptsOnly(cause)) return;
        const error = Cause.squash(cause);
        const message = isStopped(error)
          ? error.message
          : "Could not connect to the local Armada server.";
        const stdio = yield* Stdio.Stdio;
        yield* Stream.fromEffect(line({ type: "fatal", message })).pipe(
          Stream.run(stdio.stdout({ endOnDone: false })),
          Effect.ignore,
        );
      }),
    ),
    Effect.provide(
      Layer.mergeAll(
        NodeServices.layer,
        NodeCrypto.layer,
        NetService.layer,
        layerRemoteHttpClient(globalThis.fetch),
        Logger.layer([Logger.withConsoleError(Logger.formatLogFmt)]),
      ),
    ),
  ),
  { disableErrorReporting: true },
);
