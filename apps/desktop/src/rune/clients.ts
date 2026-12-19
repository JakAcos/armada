import { offersLinkedEnvironments } from "@t3tools/client-runtime/link-request";
import { makeThreadOpenLedger } from "@t3tools/client-runtime/state/thread-search";
import {
  createAgentSessionAtoms,
  createProjectWorkspaceCommands,
} from "@t3tools/client-runtime/state/projects";
import { createEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import { EnvironmentThreads } from "@t3tools/client-runtime/state/threads";
import {
  createEnvironmentShellAtoms,
  EnvironmentShells,
} from "@t3tools/client-runtime/state/shell";
import {
  createPeerLinkEnvironmentAtoms,
  createThreadHandoffEnvironmentAtoms,
} from "@t3tools/client-runtime/state/peerLinks";
import { createAuthEnvironmentAtoms } from "@t3tools/client-runtime/state/auth";
import {
  EnvironmentRegistry,
  EnvironmentSupervisor,
  ConnectionBlockedError,
} from "@t3tools/client-runtime/connection";
import { RemoteEnvironmentAuthorization } from "@t3tools/client-runtime/authorization";
import { ManagedRelay } from "@t3tools/client-runtime/relay";
import { Persistence } from "@t3tools/client-runtime/platform";
import {
  createServerEnvironmentAtoms,
  EnvironmentServers,
} from "@t3tools/client-runtime/state/server";
import {
  EnvironmentSessions,
  createEnvironmentSessionAtoms,
} from "@t3tools/client-runtime/state/session";
import { createTerminalEnvironmentAtoms } from "@t3tools/client-runtime/state/terminal";
import {
  PullRequestDiffLoader,
  PullRequestRefreshes,
} from "@t3tools/client-runtime/state/pull-requests";
import { VcsStatuses } from "@t3tools/client-runtime/state/vcs";
import {
  type EnvironmentId,
  WS_METHODS,
  AuthTerminalReadScope,
  AuthAccessReadScope,
  sessionGrantsScope,
} from "@t3tools/contracts";
import * as Option from "effect/Option";
import * as SubscriptionRef from "effect/SubscriptionRef";
import * as Effect from "effect/Effect";
import * as FiberMap from "effect/FiberMap";
import * as Layer from "effect/Layer";
import * as Queue from "effect/Queue";
import * as Stream from "effect/Stream";
import { HttpClient } from "effect/http";
import { Atom, AtomRegistry } from "effect/reactivity";

export const makeClients = Effect.fn("Armada.makeClients")(function* (
  environmentId: EnvironmentId,
  output: Queue.Enqueue<object>,
) {
  const environments = yield* EnvironmentRegistry.EnvironmentRegistry;
  const prepared = environments.run(
    environmentId,
    Effect.gen(function* () {
      const supervisor = yield* EnvironmentSupervisor.EnvironmentSupervisor;
      const current = yield* SubscriptionRef.get(supervisor.prepared);
      if (Option.isNone(current))
        return yield* new ConnectionBlockedError({
          reason: "configuration",
          detail: "The environment is not connected.",
        });
      return current.value;
    }),
  );
  const httpBaseUrl = Effect.map(prepared, (connection) => connection.httpBaseUrl);
  const cache = yield* Persistence.EnvironmentCacheStore;
  const refreshes = yield* PullRequestRefreshes.PullRequestRefreshes;
  const diffLoader = yield* PullRequestDiffLoader.PullRequestDiffLoader;
  const statuses = yield* VcsStatuses.VcsStatuses;
  const servers = yield* EnvironmentServers.EnvironmentServers;
  const authorization = yield* RemoteEnvironmentAuthorization.RemoteEnvironmentAuthorization;
  const signer = yield* ManagedRelay.ManagedRelayDpopSigner;
  const threads = yield* EnvironmentThreads.EnvironmentThreads;
  const shells = yield* EnvironmentShells.EnvironmentShells;
  const sessions = yield* EnvironmentSessions.EnvironmentSessions;
  const http = yield* HttpClient.HttpClient;
  const runtime = Atom.runtime(
    Layer.mergeAll(
      Layer.succeed(EnvironmentRegistry.EnvironmentRegistry, environments),
      Layer.succeed(Persistence.EnvironmentCacheStore, cache),
      Layer.succeed(VcsStatuses.VcsStatuses, statuses),
      Layer.succeed(PullRequestDiffLoader.PullRequestDiffLoader, diffLoader),
      Layer.succeed(PullRequestRefreshes.PullRequestRefreshes, refreshes),
      Layer.succeed(EnvironmentServers.EnvironmentServers, servers),
      Layer.succeed(RemoteEnvironmentAuthorization.RemoteEnvironmentAuthorization, authorization),
      Layer.succeed(ManagedRelay.ManagedRelayDpopSigner, signer),
      Layer.succeed(EnvironmentSessions.EnvironmentSessions, sessions),
      Layer.succeed(EnvironmentShells.EnvironmentShells, shells),
      Layer.succeed(EnvironmentThreads.EnvironmentThreads, threads),
      Layer.succeed(HttpClient.HttpClient, http),
    ),
  );
  const auth = createAuthEnvironmentAtoms(runtime);
  const terminal = createTerminalEnvironmentAtoms(runtime);
  const terminalWrite = terminal.write.permissionAtom(environmentId);
  const session = createEnvironmentSessionAtoms(runtime).sessionStateValueAtom(environmentId);
  const terminalAccess = Atom.make((get) => {
    const state = get(session);
    if (!state) return "waiting";
    if (get(terminalWrite)) return "operate";
    return sessionGrantsScope(state, AuthTerminalReadScope) ? "read" : "denied";
  });
  const writeFile = createEnvironmentRpcCommand(runtime, {
    label: "armada:projects:write-file",
    tag: WS_METHODS.projectsWriteFile,
  });
  const server = createServerEnvironmentAtoms(runtime, {
    initialConfigValueAtom: () => Atom.make(null),
  });
  const registry = yield* Effect.acquireRelease(
    Effect.sync(() => AtomRegistry.make()),
    (registry) => Effect.sync(() => registry.dispose()),
  );
  const active = yield* FiberMap.make<number, void, never>();
  const release = (id: number) => FiberMap.remove(active, id);
  const watch = <R>(id: number, stream: Stream.Stream<object, never, R>) =>
    stream.pipe(
      Stream.runForEach((event) => Queue.offer(output, event)),
      FiberMap.run(active, id),
      Effect.asVoid,
    );
  return {
    runtime,
    terminal,
    terminalAccess,
    threadOpens: makeThreadOpenLedger(),
    canListPeers: Atom.make((get) => {
      const state = get(session);
      return (
        offersLinkedEnvironments(get(server.configValueAtom(environmentId))) &&
        !!state &&
        sessionGrantsScope(state, AuthAccessReadScope)
      );
    }),
    shells: createEnvironmentShellAtoms(runtime),
    projects: createProjectWorkspaceCommands(runtime),
    agentSessions: createAgentSessionAtoms(runtime),
    peers: createPeerLinkEnvironmentAtoms(runtime),
    handoff: createThreadHandoffEnvironmentAtoms(runtime),
    auth,
    server,
    sessionState: session,
    writeFile,
    registry,
    environmentId,
    prepared,
    httpBaseUrl,
    watch,
    release,
  };
});

export type Clients = Effect.Success<ReturnType<typeof makeClients>>;
