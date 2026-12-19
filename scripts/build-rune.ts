#!/usr/bin/env node

import * as NodeRuntime from "@effect/platform-node/NodeRuntime";
import * as NodeServices from "@effect/platform-node/NodeServices";
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as Option from "effect/Option";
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

const APP_ID = "com.jakacos.armada";

const DESKTOP_ENTRY = [
  "[Desktop Entry]",
  "Type=Application",
  "Name=Armada",
  "Comment=Run and review coding agents",
  "Exec=armada %U",
  `Icon=${APP_ID}`,
  "Terminal=false",
  "Categories=Development;",
  "MimeType=x-scheme-handler/armada;text/html;application/pdf;",
  `StartupWMClass=${APP_ID}`,
  "",
].join("\n");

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
        CFBundleIdentifier: APP_ID,
        CFBundleName: "Armada",
        CFBundleExecutable: "armada",
        CFBundleIconFile: "Armada",
        CFBundleShortVersionString: version,
        CFBundleVersion: version,
        CFBundlePackageType: "APPL",
        CFBundleURLTypes: [{ CFBundleURLName: APP_ID, CFBundleURLSchemes: ["armada"] }],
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
  if (platform === "linux") {
    yield* packageLinux({
      stage,
      app: root,
      icon: path.join(repoRoot, BRAND_ASSET_PATHS.productionLinuxIconPng),
      output,
      version,
      arch,
    });
  }
});

const findTool = Effect.fn("rune.findTool")(function* (name: string) {
  const fs = yield* FileSystem.FileSystem;
  const path = yield* Path.Path;
  const dirs = ((yield* HostProcess.Environment).PATH ?? "").split(":");
  for (const dir of dirs.filter(Boolean)) {
    if (yield* fs.exists(path.join(dir, name))) return path.join(dir, name);
  }
  return undefined;
});

const glibcFloor = Effect.fn("rune.glibcFloor")(function* (files: ReadonlyArray<string>) {
  const fs = yield* FileSystem.FileSystem;
  let minor = 0;
  for (const file of files) {
    const text = new TextDecoder("latin1").decode(yield* fs.readFile(file));
    for (const [, v] of text.matchAll(/GLIBC_2\.(\d+)/g)) minor = Math.max(minor, Number(v));
  }
  return "2." + minor;
});

const normalizeModes = Effect.fn("rune.normalizeModes")(function* (root: string) {
  const fs = yield* FileSystem.FileSystem;
  const path = yield* Path.Path;
  for (const entry of ["", ...(yield* fs.readDirectory(root, { recursive: true }))]) {
    const file = path.join(root, entry);
    const info = yield* fs.stat(file);
    if ((info.mode & 0o022) === 0) continue;
    // pnpm hard links staged files from its store; copy first so the store keeps its modes.
    if (info.type === "File" && Option.getOrElse(info.nlink, () => 1n) > 1n) {
      yield* fs.copyFile(file, file + ".copy");
      yield* fs.rename(file + ".copy", file);
    }
    yield* fs.chmod(file, info.mode & 0o755);
  }
});

// The app stays one folder in /usr/lib/armada so the executable still finds `runtime` beside it;
// /usr/bin/armada is a link, and the kernel resolves it before the app reads its own path.
const packageLinux = Effect.fn("rune.packageLinux")(function* (input: {
  stage: string;
  app: string;
  icon: string;
  output: string;
  version: string;
  arch: "x64" | "arm64";
}) {
  const fs = yield* FileSystem.FileSystem;
  const path = yield* Path.Path;
  const spawner = yield* ChildProcessSpawner.ChildProcessSpawner;
  const tree = path.join(input.stage, "deb");
  const usr = path.join(tree, "usr");
  const lib = path.join(usr, "lib/armada");
  const icons = path.join(usr, "share/icons/hicolor/512x512@2/apps");
  const applications = path.join(usr, "share/applications");
  for (const dir of [path.join(usr, "bin"), path.join(usr, "lib"), icons, applications]) {
    yield* fs.makeDirectory(dir, { recursive: true });
  }
  yield* fs.rename(input.app, lib);
  yield* fs.copyFile(input.icon, path.join(icons, APP_ID + ".png"));
  yield* fs.writeFileString(path.join(applications, APP_ID + ".desktop"), DESKTOP_ENTRY);
  yield* normalizeModes(tree);
  yield* fs.symlink("../lib/armada/armada", path.join(usr, "bin/armada"));

  const missing: Array<string> = [];
  const dpkg = yield* findTool("dpkg-deb");
  if (dpkg) {
    const glibc = yield* glibcFloor([path.join(lib, "armada"), path.join(lib, "runtime/node")]);
    const size = (yield* spawner.string(ChildProcess.make("du", ["-sk", usr]))).split("\t")[0];
    const debVersion = input.version.replaceAll("-", "~");
    const debArch = input.arch === "x64" ? "amd64" : "arm64";
    yield* fs.makeDirectory(path.join(tree, "DEBIAN"));
    yield* fs.chmod(path.join(tree, "DEBIAN"), 0o755);
    yield* fs.writeFileString(
      path.join(tree, "DEBIAN/control"),
      [
        "Package: armada",
        "Version: " + debVersion,
        "Architecture: " + debArch,
        "Maintainer: JakAcos <JakAcos@users.noreply.github.com>",
        "Installed-Size: " + size,
        `Depends: libc6 (>= ${glibc}), libgcc-s1, libstdc++6, libatomic1`,
        "Section: devel",
        "Priority: optional",
        "Homepage: https://github.com/JakAcos/armada",
        "Description: Native desktop client for coding agents",
        " Armada runs a local T3 Code server and connects to remote ones.",
        "",
      ].join("\n"),
    );
    const deb = path.join(input.output, `armada_${debVersion}_${debArch}.deb`);
    yield* runCommand(
      ChildProcess.make(dpkg, ["--root-owner-group", "-Zxz", "--build", tree, deb]),
      "dpkg-deb",
    );
    yield* Effect.log("Built " + deb);
  } else missing.push("dpkg-deb (for the .deb)");

  const appimagetool = yield* findTool("appimagetool");
  if (appimagetool) {
    const appDir = path.join(input.stage, "Armada.AppDir");
    yield* fs.makeDirectory(appDir);
    yield* fs.writeFileString(path.join(appDir, APP_ID + ".desktop"), DESKTOP_ENTRY);
    yield* fs.copyFile(input.icon, path.join(appDir, APP_ID + ".png"));
    yield* normalizeModes(appDir);
    yield* fs.rename(usr, path.join(appDir, "usr"));
    yield* fs.symlink("usr/bin/armada", path.join(appDir, "AppRun"));
    yield* fs.symlink(APP_ID + ".png", path.join(appDir, ".DirIcon"));
    const machine = input.arch === "x64" ? "x86_64" : "aarch64";
    const image = path.join(input.output, `armada-${input.version}-linux-${input.arch}.AppImage`);
    yield* runCommand(
      ChildProcess.make(appimagetool, [appDir, image], { env: { ARCH: machine }, extendEnv: true }),
      "appimagetool",
    );
    yield* Effect.log("Built " + image);
  } else missing.push("appimagetool (for the AppImage)");

  if (missing.length > 0) {
    return yield* new RunePackageError({
      message: `Put ${missing.join(" and ")} on PATH. The other Linux packages are in ${input.output}.`,
    });
  }
});

const command = Command.make("build-rune", {}, () => assemble().pipe(Effect.scoped));

if (import.meta.main) {
  Command.run(command, { version: desktop.version }).pipe(
    Effect.provide(NodeServices.layer),
    NodeRuntime.runMain,
  );
}
