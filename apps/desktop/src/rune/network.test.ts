import * as NodeCrypto from "@effect/platform-node/NodeCrypto";
import * as NodeServices from "@effect/platform-node/NodeServices";
import { assert, it } from "@effect/vitest";
import { layerRemoteHttpClient } from "@t3tools/client-runtime/rpc";
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as NetService from "@t3tools/shared/Net";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as Layer from "effect/Layer";
import * as Path from "effect/Path";
import { prepare } from "./desktop.ts";

it.live("keeps server sharing preferences in the selected Armada profile across launches", () =>
  Effect.gen(function* () {
    const fs = yield* FileSystem.FileSystem;
    const path = yield* Path.Path;
    const dir = yield* fs.makeTempDirectoryScoped();
    const profile = path.join(dir, "Armada");
    const inherited = path.join(dir, "other client");
    const launch = (bundled: boolean) =>
      prepare(dir, dir, profile, bundled, path.join(dir, "server", "bin.mjs")).pipe(
        Effect.provideService(HostProcess.Environment, {
          T3CODE_HOME: inherited,
          T3CODE_HOST: "0.0.0.0",
          T3CODE_TAILSCALE_SERVE: "true",
        }),
      );
    const first = yield* launch(false);
    const initial = yield* first.exposure.backendConfig;
    assert.equal(initial.bindHost, "127.0.0.1");
    assert.isFalse(initial.tailscaleServeEnabled);
    yield* first.exposure.setTailscaleServeEnabled({ enabled: false, port: 8443 });
    const second = yield* launch(true);
    const restored = yield* second.exposure.backendConfig;
    assert.equal(restored.tailscaleServePort, 8443);
    assert.isFalse(restored.tailscaleServeEnabled);
    assert.isFalse(yield* fs.exists(inherited));
    assert.isTrue(yield* fs.exists(path.join(profile, "userdata", "desktop-settings.json")));
  }).pipe(
    Effect.provide(
      Layer.mergeAll(
        NodeServices.layer,
        NodeCrypto.layer,
        NetService.layer,
        layerRemoteHttpClient(globalThis.fetch),
      ),
    ),
  ),
);
