import {
  connectionRoutes,
  EnvironmentRegistry,
  resolveRemoteOpenHost,
} from "@t3tools/client-runtime/connection";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { awaitAtomResult } from "@t3tools/client-runtime/state/runtime";
import { createEnvironmentSessionAtoms } from "@t3tools/client-runtime/state/session";
import { createShellEnvironmentAtoms } from "@t3tools/client-runtime/state/shell";
import { buildRemoteOpenUrl, EDITORS, EditorId, type EnvironmentId } from "@t3tools/contracts";
import * as HostProcess from "@t3tools/shared/HostProcess";
import { probeRemoteEditors } from "@t3tools/shared/editor";
import {
  isAbsolutePath,
  resolveWorkspaceFilePath,
  workspaceRelativeFilePath,
} from "@t3tools/shared/path";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AtomRegistry } from "effect/reactivity";
import * as SubscriptionRef from "effect/SubscriptionRef";
import { ChildProcess, ChildProcessSpawner } from "effect/process";
import type { Clients } from "./clients.ts";

const Coordinate = Schema.Int.check(Schema.isGreaterThan(0));
const File = Schema.Struct({
  path: Schema.NonEmptyString,
  line: Coordinate,
  column: Coordinate,
});
const Request = Schema.Struct({
  cwd: Schema.NonEmptyString,
  file: Schema.optionalKey(File),
  open: Schema.optionalKey(
    Schema.Struct({ editor: EditorId, destination: Schema.NullOr(Schema.String) }),
  ),
});
export const Command = Schema.Struct({ action: Schema.Literal("editors"), request: Request });

class EditorError extends Schema.TaggedError<EditorError>()("EditorError", {
  message: Schema.String,
}) {}

const openRemote = Effect.fn("Armada.editor.openRemote")(function* (
  target: Parameters<typeof buildRemoteOpenUrl>[0],
) {
  const url = buildRemoteOpenUrl(target);
  if (!url) return yield* new EditorError({ message: "This editor cannot open an SSH workspace." });
  const platform = yield* HostProcess.Platform;
  const spawner = yield* ChildProcessSpawner.ChildProcessSpawner;
  const options = { stdin: "ignore", stdout: "ignore", stderr: "ignore" } as const;
  const command =
    platform === "win32"
      ? ChildProcess.make(
          "powershell.exe",
          [
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Process -FilePath $env:ARMADA_EDITOR_URL -ErrorAction Stop",
          ],
          { ...options, env: { ARMADA_EDITOR_URL: url } },
        )
      : ChildProcess.make(platform === "darwin" ? "open" : "xdg-open", [url], options);
  const result = yield* spawner.exitCode(command);
  if (result !== 0)
    return yield* new EditorError({
      message: "The operating system could not start this editor. Check that it handles SSH links.",
    });
});

export const make = Effect.fn("Armada.editors")(function* (
  { runtime, registry, environmentId, server }: Clients,
  primary: EnvironmentId,
) {
  const environments = yield* EnvironmentRegistry.EnvironmentRegistry;
  const probe = yield* Effect.cached(probeRemoteEditors());
  const { openInEditor } = createShellEnvironmentAtoms(runtime);
  const permission = openInEditor.permissionAtom(environmentId);
  const session = createEnvironmentSessionAtoms(runtime).sessionStateAtom(environmentId);
  const configAtom = server.configValueAtom(environmentId);
  const execute = Effect.fn("Armada.editors.handle")(
    function* (id: number, request: typeof Request.Type) {
      const { cwd, file, open } = request;
      const path = file ? resolveWorkspaceFilePath(file.path, cwd) : cwd;
      if (!isAbsolutePath(cwd) || (file && workspaceRelativeFilePath(path, cwd) === null))
        return yield* new EditorError({ message: "Choose a file in the current workspace." });
      const config = registry.get(configAtom);
      if (!config)
        return yield* new EditorError({ message: "Wait for the environment to connect." });
      const local = environmentId === primary;
      if (local && !registry.get(permission)) {
        yield* awaitAtomResult(registry, session).pipe(Effect.timeout("6 seconds"));
      }
      if (local && !registry.get(permission))
        return yield* new EditorError({
          message: "This session cannot open applications on this computer.",
        });
      const entry = (yield* SubscriptionRef.get(environments.entries)).get(environmentId);
      const remote =
        local || !entry
          ? undefined
          : resolveRemoteOpenHost(connectionRoutes(entry), config.remoteOpenTargets);
      if (!local && !remote)
        return yield* new EditorError({
          message: "Connect over SSH or enable a reachable SSH address for this environment.",
        });
      const destination = remote
        ? (remote.username ? remote.username + "@" : "") + remote.host
        : null;
      const installed = local ? config.availableEditors : yield* probe;
      const available: ReadonlyArray<EditorId> =
        !local && installed.length === 0 ? ["vscode"] : installed;
      const choices = EDITORS.filter(
        ({ id }) =>
          available.includes(id) &&
          (id !== "file-manager" || !file || config.shellRevealInFileManager),
      );
      if (!open)
        return {
          type: "editors",
          id,
          path,
          destination,
          choices: choices.map(({ id, label }) => ({
            id,
            label: id === "file-manager" && file ? "Reveal in file manager" : label,
          })),
        };
      if (open.destination !== destination || !choices.some(({ id }) => open.editor === id))
        return yield* new EditorError({
          message: "The editor or destination changed. Reopen the editor picker.",
        });
      if (remote) {
        yield* openRemote({
          editor: open.editor,
          ...remote,
          absolutePath: path,
          isFile: file !== undefined,
        });
      } else {
        const reveal = open.editor === "file-manager" && file !== undefined;
        yield* openInEditor.run(registry, {
          environmentId,
          input: {
            editor: open.editor,
            cwd: path,
            projectRoot: cwd,
            position: file && !reveal ? { line: file.line, column: file.column } : {},
            ...(reveal ? { reveal } : {}),
          },
        });
      }
      return { type: "editors", id, opened: open.editor };
    },
    (effect, id) =>
      effect.pipe(
        Effect.catch((error) =>
          Effect.succeed({
            type: "editors",
            id,
            error: thrownErrorMessage(error) ?? "Could not open this editor.",
          }),
        ),
      ),
  );
  return (id: number, request: typeof Request.Type) => {
    if (request.open) return Stream.fromEffect(execute(id, request));
    return AtomRegistry.toStream(registry, configAtom).pipe(
      Stream.zipLatest(AtomRegistry.toStream(registry, permission)),
      Stream.mapEffect(() => execute(id, request)),
    );
  };
});
