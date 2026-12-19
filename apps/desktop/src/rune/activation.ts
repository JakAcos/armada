import * as FileSystem from "effect/FileSystem";
import * as NodeOS from "node:os";
import type { EnvironmentRegistry } from "@t3tools/client-runtime/connection";
import { handleDesktopAppActivationRequest } from "@t3tools/client-runtime/desktop-app-activation";
import * as Operations from "@t3tools/client-runtime/operations";
import {
  findProjectByPath,
  inferProjectTitleFromPath,
} from "@t3tools/client-runtime/state/projects";
import { runEnvironmentCommand } from "@t3tools/client-runtime/state/runtime";
import { EnvironmentServers } from "@t3tools/client-runtime/state/server";
import type { EnvironmentSessions } from "@t3tools/client-runtime/state/session";
import { EnvironmentShells } from "@t3tools/client-runtime/state/shell";
import {
  type DesktopAppActivationRequest,
  type DesktopAppActivationResponse,
  type EnvironmentId,
  ProjectId,
  type ThreadId,
} from "@t3tools/contracts";
import { resolveDesktopAppControlAddress } from "@t3tools/shared/desktopAppControl";
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as Deferred from "effect/Deferred";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Path from "effect/Path";
import * as Queue from "effect/Queue";
import * as Stream from "effect/Stream";
import * as SecureRandom from "effect/crypto/SecureRandom";
import { DesktopAppActivationBroker } from "../app/DesktopAppActivationBroker.ts";
import { startDesktopAppControlServer } from "../app/DesktopAppControlServer.ts";

const open = Effect.fn("Armada.activation.open")(function* (
  environmentId: EnvironmentId,
  request: DesktopAppActivationRequest,
  reveal: (projectId: ProjectId) => Effect.Effect<ThreadId | null>,
) {
  const servers = yield* EnvironmentServers.EnvironmentServers;
  const shells = yield* EnvironmentShells.EnvironmentShells;
  const random = yield* SecureRandom.SecureRandom;
  const path = yield* Path.Path;
  if (!path.isAbsolute(request.workspaceRoot) || request.workspaceRoot.includes("\0")) {
    return {
      version: 1,
      requestId: request.requestId,
      ok: false,
      code: "invalid-request",
      message: "Choose an absolute local workspace path.",
    } satisfies DesktopAppActivationResponse;
  }
  const projects = shells.changes(environmentId).pipe(
    Stream.filter((state) => state.status === "live" && Option.isSome(state.snapshot)),
    Stream.map((state) => Option.getOrThrow(state.snapshot).projects),
  );
  const [config, initial] = yield* Effect.all(
    [
      servers.config(environmentId).pipe(
        Stream.filter((config) => config !== null),
        Stream.runHead,
      ),
      Stream.runHead(projects),
    ],
    { concurrency: "unbounded" },
  );
  const workspace = Option.getOrUndefined(initial);
  const server = Option.getOrUndefined(config);
  const run = Effect.runPromiseWith(
    yield* Effect.context<
      EnvironmentRegistry.EnvironmentRegistry | EnvironmentSessions.EnvironmentSessions
    >(),
  );
  const wait = (projectId: ProjectId) =>
    projects.pipe(
      Stream.filter((rows) => rows.some((p) => p.id === projectId && p.archivedAt === null)),
      Stream.runHead,
      Effect.asVoid,
    );
  return yield* Effect.promise((signal) =>
    handleDesktopAppActivationRequest(request, {
      getTarget: () =>
        server && workspace ? { environmentId, platform: server.environment.platform.os } : null,
      findProject: (_, root) => {
        const project = findProjectByPath(workspace ?? [], root);
        return project
          ? { id: project.id, environmentId, workspaceRoot: project.workspaceRoot }
          : null;
      },
      createProject: async (_, workspaceRoot) => {
        const projectId = ProjectId.make(await run(random.uuidV4(), { signal }));
        await run(
          runEnvironmentCommand(
            environmentId,
            Operations.createProject({
              projectId,
              workspaceRoot,
              title: inferProjectTitleFromPath(workspaceRoot),
              createWorkspaceRootIfMissing: false,
              defaultModelSelection: null,
            }).pipe(Effect.provideService(SecureRandom.SecureRandom, random)),
          ),
          { signal },
        );
        return projectId;
      },
      waitForProject: ({ projectId }) => run(wait(projectId), { signal }),
      openThread: async ({ projectId }) => {
        const project = workspace?.find((row) => row.id === projectId);
        if (project?.archivedAt != null) {
          await run(
            runEnvironmentCommand(
              environmentId,
              Operations.updateProject({ projectId, archived: false }).pipe(
                Effect.provideService(SecureRandom.SecureRandom, random),
              ),
            ),
            { signal },
          );
          await run(wait(projectId), { signal });
        }
        const threadId = await run(reveal(projectId), { signal });
        return threadId ? { threadId } : null;
      },
    }),
  );
});

export const listen = Effect.fn("Armada.activation.listen")(function* (
  home: string,
  primary: EnvironmentId,
  output: Queue.Enqueue<object>,
) {
  const path = yield* Path.Path;
  const platform = yield* HostProcess.Platform;
  const userId = yield* HostProcess.UserId;
  const address = resolveDesktopAppControlAddress({
    stateDir: path.resolve(home, "userdata"),
    platform,
    userId,
    tempDir: NodeOS.tmpdir(),
    joinPath: path.join,
  });
  const inbox = yield* Queue.unbounded<DesktopAppActivationRequest>();
  const broker = new DesktopAppActivationBroker({ requestTimeoutMs: 15_000, activate: () => {} });
  const closed = new WeakMap<DesktopAppActivationRequest, Deferred.Deferred<void>>();
  broker.registerRenderer((request) => {
    Queue.offerUnsafe(inbox, request);
  });
  const handle = (request: DesktopAppActivationRequest) => {
    const done = Deferred.makeUnsafe<void>();
    closed.set(request, done);
    return broker.request(request).finally(() => {
      Deferred.doneUnsafe(done, Effect.void);
    });
  };
  yield* Effect.addFinalizer(() => Effect.sync(() => broker.close()));
  const server = yield* Effect.acquireRelease(
    Effect.tryPromise({
      try: () =>
        startDesktopAppControlServer({
          ...address,
          platform,
          userId,
          handle,
          cancel: (requestId) => broker.cancel(requestId),
          onReclaimError: () => {
            Queue.offerUnsafe(output, {
              type: "error",
              message: "Could not restore the local CLI socket.",
            });
          },
        }),
      catch: () => "unavailable" as const,
    }),
    (server) => Effect.promise(() => server.close()),
  ).pipe(Effect.orElseSucceed(() => null));
  if (!server) {
    yield* Queue.offer(output, {
      type: "error",
      message: "Could not listen for local CLI requests.",
    });
  }
  let serial = 0;
  let current: { id: number; response: Deferred.Deferred<ThreadId | null> } | undefined;
  const process = Effect.fn("Armada.activation.process")(function* (
    request: DesktopAppActivationRequest,
  ) {
    const done = closed.get(request);
    if (!done || (yield* Deferred.isDone(done))) return;
    const id = ++serial;
    const response = yield* Deferred.make<ThreadId | null>();
    const reveal = Effect.fn("Armada.activation.reveal")(function* (projectId: ProjectId) {
      current = { id, response };
      yield* Queue.offer(output, { type: "activation", id, projectId, environmentId: primary });
      return yield* Deferred.await(response);
    });
    yield* open(primary, request, reveal).pipe(
      Effect.matchCause({
        onSuccess: (response) => broker.complete(response),
        onFailure: () =>
          broker.complete({
            version: 1,
            ok: false,
            requestId: request.requestId,
            code: "internal-error",
            message: "Could not open the local workspace.",
          }),
      }),
      Effect.raceFirst(Deferred.await(done)),
      Effect.ensuring(
        Effect.gen(function* () {
          if (current?.id === id) {
            current = undefined;
            if (!(yield* Deferred.isDone(response)))
              yield* Queue.offer(output, { type: "activationCancelled", id });
          }
        }),
      ),
    );
  });
  yield* Stream.fromQueue(inbox).pipe(Stream.runForEach(process), Effect.forkScoped);
  const folders = yield* Queue.bounded<ReadonlyArray<string>>(16);
  const fs = yield* FileSystem.FileSystem;
  const random = yield* SecureRandom.SecureRandom;
  const addFolder = Effect.fn("Armada.activation.folder")(function* (workspaceRoot: string) {
    const folder =
      path.isAbsolute(workspaceRoot) &&
      (yield* fs.stat(workspaceRoot).pipe(Effect.orElseSucceed(() => null)))?.type === "Directory";
    if (!folder || !(platform === "linux" || platform === "darwin" || platform === "win32")) {
      yield* Queue.offer(output, {
        type: "error",
        message:
          "Drop a folder on the sidebar to open it. Drop files in a conversation to attach them.",
      });
      return;
    }
    const requestId = yield* random.uuidV4().pipe(Effect.orDie);
    const result = yield* Effect.promise(() =>
      handle({ version: 1, type: "open-workspace", requestId, workspaceRoot, platform }),
    );
    if (!result.ok) yield* Queue.offer(output, { type: "error", message: result.message });
  });
  yield* Stream.fromQueue(folders).pipe(
    Stream.runForEach((paths) => Effect.forEach(paths, addFolder, { discard: true })),
    Effect.forkScoped,
  );
  return {
    acknowledge(id: number, thread: ThreadId | null) {
      if (current?.id === id) Deferred.doneUnsafe(current.response, Effect.succeed(thread));
    },
    openFolders(paths: ReadonlyArray<string>) {
      if (!Queue.offerUnsafe(folders, paths))
        Queue.offerUnsafe(output, {
          type: "error",
          message: "Finish opening the previous folders and try again.",
        });
    },
  };
});
