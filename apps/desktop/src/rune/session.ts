import {
  EnvironmentRegistry,
  type PrimaryConnectionTarget,
} from "@t3tools/client-runtime/connection";
import { AuthStandardClientScopes } from "@t3tools/contracts";
import { setPairingTokenOnUrl } from "@t3tools/shared/remote";
import { AtomRegistry } from "effect/reactivity";
import { DesktopServerExposure } from "../backend/DesktopServerExposure.ts";
import * as Providers from "./providers.ts";
import * as Browser from "./browser.ts";
import * as Network from "./network.ts";
import * as Devices from "./devices.ts";
import * as Connections from "./connections.ts";
import * as Rewind from "./rewind.ts";
import * as Checkpoints from "./checkpoints.ts";
import * as Queued from "./queue.ts";
import * as Catalog from "./catalog.ts";
import * as Completions from "./completions.ts";
import { EnvironmentShells } from "@t3tools/client-runtime/state/shell";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  EnvironmentThreads,
  shouldShowLoadEarlierControl,
  threadsThatWentIdle,
  pendingSubagentRequestsByThread,
} from "@t3tools/client-runtime/state/threads";
import { presentThreadShell } from "@t3tools/client-runtime/state/models";
import { isListedThreadLineage } from "@t3tools/contracts";
import * as Deferred from "effect/Deferred";
import type {
  EnvironmentId,
  ThreadId,
  OrchestrationV2ShellSnapshot,
  ServerConfig,
} from "@t3tools/contracts";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Queue from "effect/Queue";
import * as Stream from "effect/Stream";

import * as SubscriptionRef from "effect/SubscriptionRef";
import { makeClients } from "./clients.ts";
import * as Review from "./review.ts";
import * as Media from "./media.ts";
import * as Files from "./files.ts";
import * as Terminal from "./terminal.ts";
import * as Commands from "./commands.ts";
import { timeline } from "./timeline.ts";
import { makeNotifications } from "./notifications.ts";

function shell(snapshot: OrchestrationV2ShellSnapshot) {
  return {
    projects: snapshot.projects.map(
      ({ id, title, workspaceRoot, defaultModelSelection, pinnedAt, archivedAt }) => ({
        id,
        title,
        workspaceRoot,
        defaultModelSelection,
        pinned: pinnedAt != null,
        archived: archivedAt != null,
      }),
    ),
    threads: snapshot.threads.map((thread) => ({
      id: thread.id,
      title: thread.title,
      projectId: thread.projectId,
      modelSelection: thread.modelSelection,
      runtimeMode: thread.runtimeMode,
      interactionMode: thread.interactionMode,
      status: thread.status,
      branch: thread.branch,
      worktreePath: thread.worktreePath,
      activeRunId: thread.activeRunId,
      updatedAt: DateTime.toEpochMillis(thread.updatedAt),
      archived: thread.archivedAt !== null,
      pinned: thread.pinnedAt != null,
      settled: thread.settledAt !== null,
      snoozedUntil: thread.snoozedUntil ? DateTime.toEpochMillis(thread.snoozedUntil) : null,
      attention: thread.pendingRuntimeRequest !== null,
      error: thread.lastError,
    })),
  };
}

function providers(config: ServerConfig) {
  return config.providers.map((provider) => ({
    id: provider.instanceId,
    name: provider.displayName ?? provider.driver,
    driver: provider.driver,
    supportsRollback: provider.supportsConversationRollback !== false,
    enabled: provider.enabled,
    overrides: Object.fromEntries(
      Object.entries(config.settings.projectSettingsOverrides).flatMap(([id, settings]) => {
        const enabled = settings.providerInstances?.[provider.instanceId]?.enabled;
        return enabled === undefined ? [] : [[id, enabled]];
      }),
    ),
    installed: provider.installed,
    status: provider.status,
    message: provider.message,
    models: Catalog.modelSummaries(provider),
    runtimeModes: provider.supportedRuntimeModes,
  }));
}

export const session = Effect.fn("Armada.session")(function* (
  target: PrimaryConnectionTarget,
  input: Queue.Dequeue<string>,
  output: Queue.Enqueue<object>,
  webOrigin: string | undefined,
  resume: EnvironmentId | null | undefined,
) {
  let active = target.environmentId;
  if (resume && resume !== active) {
    const registry = yield* EnvironmentRegistry.EnvironmentRegistry;
    const entry = (yield* SubscriptionRef.get(registry.entries)).get(resume);
    if (Connections.resolveSwitch(entry) === undefined) active = resume;
    else
      yield* Queue.offer(output, {
        type: "environmentChanged",
        environmentId: active,
        primary: true,
      });
  }
  yield* Connections.observe(output).pipe(Effect.forkScoped);
  while (true) {
    const selected = yield* workspace(
      active,
      target.environmentId,
      input,
      output,
      active === target.environmentId ? webOrigin : undefined,
    ).pipe(Effect.scoped);
    active = selected.environmentId;
    // Close all readers for the old environment before telling the window to accept the new one.
    yield* Queue.offer(output, {
      type: "environmentChanged",
      id: selected.id,
      environmentId: active,
      primary: active === target.environmentId,
    });
  }
});

const workspace = Effect.fn("Armada.workspace")(function* (
  environmentId: EnvironmentId,
  primary: EnvironmentId,
  input: Queue.Dequeue<string>,
  output: Queue.Enqueue<object>,
  webOrigin: string | undefined,
) {
  const registry = yield* EnvironmentRegistry.EnvironmentRegistry;
  const next = yield* Deferred.make<{ environmentId: EnvironmentId; id: number }>();
  const clients = yield* makeClients(environmentId, output);
  const { auth } = clients;
  const exposure = yield* DesktopServerExposure;
  const devices = Devices.make(
    clients,
    environmentId === primary && webOrigin ? exposure.getAdvertisedEndpoints : Effect.succeed([]),
    SubscriptionRef.get(registry.entries).pipe(
      Effect.map((entries) => {
        if (environmentId === primary) return webOrigin;
        const profile = Option.getOrNull(entries.get(environmentId)?.profile ?? Option.none());
        return profile?._tag === "BearerConnectionProfile" ? profile.httpBaseUrl : undefined;
      }),
    ),
  );
  const providerSettings = Providers.make(clients, primary);
  const browser = Browser.make(clients);
  const terminal = Terminal.make(clients);
  const review = Review.make(clients);
  const selected = yield* SubscriptionRef.make<ThreadId | null>(null);
  const threads = yield* EnvironmentThreads.EnvironmentThreads;
  const shells = yield* EnvironmentShells.EnvironmentShells;
  const catalog = Catalog.make(clients);
  const send = (event: object) => Queue.offer(output, event);
  const details = SubscriptionRef.changes(selected).pipe(
    Stream.switchMap((threadId) => {
      if (threadId === null) return Stream.empty;
      const project = timeline();
      return threads.changes({ environmentId, threadId }).pipe(
        Stream.map((state) => ({
          type: "thread",
          threadId,
          status: state.status,
          error: Option.match(state.error, {
            onSome: (error) => error.message,
            onNone: () => state.history.error,
          }),
          hasMore: shouldShowLoadEarlierControl(state.history),
          loading: state.history.loading,
          patch: Option.match(state.data, {
            onSome: (data) => project(data, state.history),
            onNone: () => null,
          }),
        })),
      );
    }),
    Stream.runForEach(send),
  );
  const handle = Effect.fn("Armada.handle")(function* (line: string) {
    const decoded = Commands.decode(line);
    if (Option.isNone(decoded)) {
      const id = Commands.decodeId(line);
      const error = "The desktop request was invalid.";
      yield* send(
        Option.isSome(id)
          ? { type: "result", id: id.value.id, error }
          : { type: "error", message: error },
      );
      return;
    }
    const { id, command } = decoded.value;
    if (!Connections.addressedTo(decoded.value, environmentId, primary)) {
      yield* send({ type: "result", id, error: "The selected environment changed. Try again." });
      return;
    }
    if (command.action === "connections") {
      const action = Connections.run(environmentId, command.request).pipe(
        Effect.matchEffect({
          onSuccess: Effect.fn("Armada.connections.select")(function* (result) {
            if (result.selected !== undefined && result.selected !== environmentId) {
              yield* Deferred.succeed(next, { environmentId: result.selected, id });
              return yield* Effect.never;
            }
            yield* send({ type: "result", id, paired: result.paired, sshHosts: result.sshHosts });
          }),
          onFailure: (error) =>
            send({
              type: "result",
              id,
              error: thrownErrorMessage(error) ?? "Could not update the connection.",
            }),
        }),
      );
      if (
        command.request.type === "pair" ||
        command.request.type === "ssh" ||
        command.request.type === "discoverSsh"
      )
        yield* action.pipe(Effect.forkScoped);
      else yield* action;
      return;
    }
    if (command.action === "network") {
      yield* clients.watch(
        id,
        Stream.fromEffect(Network.handle(clients, primary, id, command.request)),
      );
      return;
    }
    if (command.action === "providerSettings") {
      yield* clients.watch(id, providerSettings(id, command.request));
      return;
    }
    if (command.action === "devices") {
      yield* clients.watch(id, devices(id, command.request));
      return;
    }
    if (command.action === "openClient") {
      if (!webOrigin) {
        yield* send({
          type: "result",
          id,
          error:
            "Build the web client with vp run --filter t3 build and restart without a Vite redirect.",
        });
        return;
      }
      yield* auth.createPairingCredential
        .run(clients.registry, {
          environmentId,
          input: { label: "Armada browser", scopes: AuthStandardClientScopes },
        })
        .pipe(
          Effect.matchEffect({
            onSuccess: ({ credential, id: linkId }) =>
              send({
                type: "openClient",
                linkId,
                url: setPairingTokenOnUrl(new URL("/pair", webOrigin), credential).href,
              }),
            onFailure: () =>
              send({ type: "result", id, error: "Could not pair the browser with Armada." }),
          }),
        );
      return;
    }
    if (command.action === "cancelPairing") {
      yield* auth.revokePairingLink
        .run(clients.registry, {
          environmentId,
          input: { id: command.linkId },
        })
        .pipe(
          Effect.catch(() =>
            send({ type: "error", message: "Could not revoke the unused browser link." }),
          ),
        );
      return;
    }
    if (command.action === "select") {
      yield* SubscriptionRef.set(selected, command.threadId);
      return;
    }
    if (command.action === "release") {
      yield* clients.release(command.watchId);
      return;
    }
    if (command.action === "complete") {
      yield* clients.watch(id, Stream.fromEffect(Completions.handle(clients, id, command)));
      return;
    }
    if (command.action === "catalog") {
      yield* clients.watch(id, catalog(id, command));
      return;
    }
    if (command.action === "rewind") {
      const job = Rewind.handle(clients, id, command);
      if (command.confirm) yield* job.pipe(Effect.flatMap(send), Effect.forkScoped);
      else yield* clients.watch(id, Stream.fromEffect(job));
      return;
    }
    if (command.action === "checkpointDiff") {
      yield* clients.watch(
        id,
        Stream.fromEffect(Checkpoints.read(environmentId, id, command.input)),
      );
      return;
    }
    if (command.action === "review") {
      yield* clients.watch(id, review(id, command.request));
      return;
    }
    if (command.action === "attachment") {
      yield* clients.watch(id, Stream.fromEffect(Media.handle(clients, id, command)));
      return;
    }
    if (command.action === "files") {
      yield* clients.watch(id, Stream.fromEffect(Files.handle(environmentId, id, command.request)));
      return;
    }
    if (command.action === "browser") {
      yield* browser.handle(id, command.request);
      return;
    }
    if (command.action === "terminal") {
      const job = terminal.handle(id, command.request).pipe(
        Effect.catch((error) =>
          send({
            type: "result",
            id,
            error: thrownErrorMessage(error) ?? "Terminal command failed.",
          }),
        ),
      );
      if (command.request.type === "write" || command.request.type === "resize") {
        yield* job.pipe(Effect.forkScoped);
      } else {
        yield* job;
      }
      return;
    }
    const action = Effect.gen(function* () {
      if (command.action === "history") {
        yield* threads.loadEarlier({ environmentId, threadId: command.threadId });
        return {};
      }
      if (command.action === "queue") return yield* Queued.run(clients, command);
      return yield* Commands.run(clients, command);
    });
    const job = Effect.matchEffect(action, {
      onFailure: (error) =>
        send({
          type: "result",
          id,
          error: thrownErrorMessage(error) ?? "The server could not complete this action.",
        }),
      onSuccess: (result) => send({ type: "result", id, ...result }),
    });
    if (
      (command.action === "send" && command.attachments?.length) ||
      (command.action === "queue" && command.request.type === "edit")
    ) {
      yield* job.pipe(Effect.forkScoped);
    } else {
      yield* job;
    }
  });
  const sessionScope = yield* Effect.scope;
  const notifications = yield* makeNotifications();
  let seen: ReturnType<typeof threadsThatWentIdle>["seen"] = new Map();
  const scoped = new WeakMap<
    OrchestrationV2ShellSnapshot["threads"][number],
    ReturnType<typeof presentThreadShell>
  >();
  const observeThreads = Effect.fn("Armada.session.observeThreads")(function* (
    snapshot: OrchestrationV2ShellSnapshot,
  ) {
    const requests = pendingSubagentRequestsByThread(snapshot.threads);
    const listed = snapshot.threads
      .filter((thread) => isListedThreadLineage(thread.lineage))
      .map((thread) => {
        const retained = scoped.get(thread);
        const request = requests.get(thread.id);
        const pending = request === "user_only_input" ? "user_input" : (request ?? null);
        if (retained && retained.pendingSubagentRequest === pending) return retained;
        const row = presentThreadShell(environmentId, thread, pending);
        scoped.set(thread, row);
        return row;
      });
    const now = yield* DateTime.now;
    notifications.observe(listed, DateTime.toEpochMillis(now));
    const update = threadsThatWentIdle(
      seen,
      listed.filter((thread) => thread.archivedAt === null),
      DateTime.formatIso(now),
    );
    seen = update.seen;
    if (update.idle.length) {
      yield* Effect.forEach(update.idle, (ref) => threads.saveLatestPage(ref), {
        concurrency: 2,
        discard: true,
      }).pipe(Effect.forkIn(sessionScope));
    }
  });
  const projectEvents = shells.changes(environmentId).pipe(
    Stream.tap((state) =>
      state.status === "live" && Option.isSome(state.snapshot)
        ? observeThreads(state.snapshot.value)
        : notifications.pause,
    ),
    Stream.runForEach((state) =>
      send({
        type: "shell",
        environmentId,
        status: state.status,
        error: Option.match(state.error, { onSome: (error) => error.message, onNone: () => null }),
        data: Option.match(state.snapshot, { onSome: shell, onNone: () => null }),
      }),
    ),
  );
  const serverEvents = AtomRegistry.toStream(
    clients.registry,
    clients.server.configValueAtom(environmentId),
  ).pipe(
    Stream.runForEach((config) =>
      config === null
        ? Effect.void
        : send({
            type: "providers",
            providers: providers(config),
            freshContext: config.environment.capabilities.freshContext === true,
            defaultModelSelection: config.settings.defaultModelSelection,
            defaultRuntimeMode: config.settings.defaultRuntimeMode,
          }),
    ),
  );
  const observers = Effect.all(
    [
      registry
        .stateChanges(environmentId)
        .pipe(
          Stream.runForEach((state) =>
            send({ type: "connection", status: state.phase, error: state.lastFailure?.detail }),
          ),
        ),
      terminal.metadata.pipe(Stream.runForEach(send)),
      SubscriptionRef.changes(selected).pipe(
        Stream.switchMap((threadId) => (threadId === null ? Stream.empty : browser.tabs(threadId))),
        Stream.runForEach(send),
      ),
      details,
      projectEvents,
      Stream.runForEach(notifications.events, send),
      serverEvents,
      Queue.take(input).pipe(Effect.flatMap(handle), Effect.forever),
    ],
    { concurrency: "unbounded", discard: true },
  );
  return yield* Effect.raceFirst(
    Deferred.await(next),
    observers.pipe(Effect.andThen(Effect.never)),
  );
});
