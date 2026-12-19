#!/usr/bin/env node

import * as NodeRuntime from "@effect/platform-node/NodeRuntime";
import * as NodeServices from "@effect/platform-node/NodeServices";
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as Path from "effect/Path";
import * as Schema from "effect/Schema";
import { Command } from "effect/cli";
import { ChildProcess, ChildProcessSpawner } from "effect/process";
import { build } from "esbuild";
import Plist from "plist";
import desktop from "../apps/desktop/package.json" with { type: "json" };
import { runCommand, stageRuntimeExternals, stageRuntimeFiles } from "./build-cli-archive.ts";
import { generateMacIconSet } from "./build-desktop-artifact.ts";
import { BRAND_ASSET_PATHS } from "./lib/brand-assets.ts";
import { windowsSystemTar } from "./lib/windows-tar.ts";

class RunePackageError extends Schema.TaggedError<RunePackageError>()("RunePackageError", {
  message: Schema.String,
  cause: Schema.optionalKey(Schema.Defect()),
}) {}

const decodeSystem = Schema.decodeUnknownEffect(Schema.Literals(["linux", "darwin", "win32"]));
const decodeArch = Schema.decodeUnknownEffect(Schema.Literals(["x64", "arm64"]));
const decodeMetadata = Schema.decodeEffect(
  Schema.fromJsonString(
    Schema.Struct({
      target_directory: Schema.String,
      packages: Schema.Array(Schema.Struct({ name: Schema.String, manifest_path: Schema.String })),
    }),
  ),
);

const metadata = Effect.fn("rune.metadata")(function* (manifest: string, host: string) {
  const spawner = yield* ChildProcessSpawner.ChildProcessSpawner;
  return yield* spawner
    .string(
      ChildProcess.make("cargo", [
        "metadata",
        "--format-version",
        "1",
        "--locked",
        "--offline",
        "--filter-platform",
        host,
        "--manifest-path",
        manifest,
      ]),
    )
    .pipe(Effect.flatMap(decodeMetadata));
});

const assemble = Effect.fn("rune.assemble")(function* () {
  const fs = yield* FileSystem.FileSystem;
  const path = yield* Path.Path;
  const spawner = yield* ChildProcessSpawner.ChildProcessSpawner;
  const repoRoot = yield* path.fromFileUrl(new URL("..", import.meta.url));
  const system = yield* decodeSystem(yield* HostProcess.Platform);
  const arch = yield* decodeArch(yield* HostProcess.Architecture);
  const platform = system === "win32" ? "win" : system === "darwin" ? "mac" : "linux";
  const suffix = platform === "win" ? ".exe" : "";
  const node = yield* HostProcess.ExecutablePath;
  const host = (yield* spawner.string(
    ChildProcess.make("rustc", ["--print", "host-tuple"]),
  )).trim();
  const app = yield* metadata(path.join(repoRoot, "native/armada/Cargo.toml"), host);
  const monitor = yield* metadata(path.join(repoRoot, "native/resource-monitor/Cargo.toml"), host);
  const rune = app.packages.find((p) => p.name === "rune");
  if (!rune) return yield* new RunePackageError({ message: "Cargo did not resolve Rune." });
  const runeRoot = path.resolve(path.dirname(rune.manifest_path), "../..");
  const version = desktop.version;
  const stage = yield* fs.makeTempDirectoryScoped({ prefix: "armada-" });
  const name = platform === "mac" ? "Armada.app" : "Armada";
  const root = path.join(stage, name);
  const dir = platform === "mac" ? path.join(root, "Contents/MacOS") : root;
  const runtime = path.join(dir, "runtime");
  const server = path.join(runtime, "server");
  yield* fs.makeDirectory(runtime, { recursive: true });
  yield* stageRuntimeExternals({ repoRoot, stageDir: runtime, platform, arch, version });
  yield* stageRuntimeFiles(path.join(repoRoot, "apps/server/dist"), server);
  if (!(yield* fs.exists(path.join(server, "client/index.html")))) {
    return yield* new RunePackageError({
      message: "Build the web client with vp run --filter t3 build.",
    });
  }
  yield* Effect.tryPromise({
    try: () =>
      build({
        absWorkingDir: repoRoot,
        entryPoints: ["apps/desktop/src/rune/main.ts"],
        platform: "node",
        target: "node26",
        format: "esm",
        bundle: true,
        minify: true,
        legalComments: "external",
        external: ["ffi-rs"],
        banner: {
          js: 'import {createRequire} from "node:module"; const require = createRequire(import.meta.url);',
        },
        outfile: path.join(runtime, "armada.mjs"),
      }),
    catch: (cause) =>
      new RunePackageError({ message: "Could not bundle Armada's client runtime.", cause }),
  });

  const monitorName = "t3-resource-monitor" + suffix;
  yield* fs.makeDirectory(path.join(server, "resource-monitor"), { recursive: true });
  for (const [from, to] of [
    [
      path.join(app.target_directory, "release", "armada" + suffix),
      path.join(dir, "armada" + suffix),
    ],
    [
      path.join(monitor.target_directory, "release", monitorName),
      path.join(server, "resource-monitor", monitorName),
    ],
    [node, path.join(runtime, "node" + suffix)],
  ] as const) {
    yield* fs.copyFile(from, to);
    if (platform !== "win") yield* fs.chmod(to, 0o755);
  }

  yield* fs.copyFile(path.join(repoRoot, "LICENSE"), path.join(dir, "LICENSE"));
  yield* fs.copyFile(path.join(runeRoot, "LICENSE"), path.join(runtime, "LICENSE.rune"));
  yield* fs.copyFile(
    path.join(runeRoot, "THIRD_PARTY_NOTICES.md"),
    path.join(runtime, "RUNE_NOTICES.md"),
  );
  const nodeDir = path.dirname(node);
  const nodeLicense = path.join(nodeDir, platform === "win" ? "LICENSE" : "../LICENSE");
  yield* fs.copyFile(nodeLicense, path.join(runtime, "LICENSE.node"));
  if (platform === "mac") {
    const resources = path.join(root, "Contents/Resources");
    yield* fs.makeDirectory(resources, { recursive: true });
    yield* generateMacIconSet(
      path.join(repoRoot, BRAND_ASSET_PATHS.productionMacIconPng),
      path.join(resources, "Armada.icns"),
      stage,
      path,
      false,
    );
    yield* fs.writeFileString(
      path.join(root, "Contents/Info.plist"),
      Plist.build({
        CFBundleIdentifier: "com.jakacos.armada",
        CFBundleName: "Armada",
        CFBundleExecutable: "armada",
        CFBundleIconFile: "Armada",
        CFBundleShortVersionString: version,
        CFBundleVersion: version,
        CFBundlePackageType: "APPL",
        CFBundleURLTypes: [
          { CFBundleURLName: "com.jakacos.armada", CFBundleURLSchemes: ["armada"] },
        ],
        CFBundleDocumentTypes: [
          {
            CFBundleTypeName: "Web document",
            CFBundleTypeRole: "Viewer",
            LSHandlerRank: "Alternate",
            LSItemContentTypes: ["public.html", "com.adobe.pdf"],
          },
        ],
        NSHighResolutionCapable: true,
      }),
    );
  }

  const output = path.join(repoRoot, "build/rune");
  const file = path.join(
    output,
    ["armada", version, system, arch].join("-") + (platform === "win" ? ".zip" : ".tar.gz"),
  );
  yield* fs.makeDirectory(output, { recursive: true });
  const tar = platform === "win" ? windowsSystemTar() : "tar";
  const args = platform === "win" ? ["-a", "-c", "-f"] : ["-czf"];
  yield* runCommand(ChildProcess.make(tar, [...args, file, "-C", stage, name]), "Armada archive");
  yield* Effect.log("Built " + file);
});

const command = Command.make("build-rune", {}, () => assemble().pipe(Effect.scoped));

if (import.meta.main) {
  Command.run(command, { version: desktop.version }).pipe(
    Effect.provide(NodeServices.layer),
    NodeRuntime.runMain,
  );
}
