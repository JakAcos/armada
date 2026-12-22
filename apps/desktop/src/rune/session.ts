import {
  EnvironmentRegistry,
  type PrimaryConnectionTarget,
} from "@t3tools/client-runtime/connection";
import { AuthStandardClientScopes } from "@t3tools/contracts";
import { setPairingTokenOnUrl } from "@t3tools/shared/remote";
import { AtomRegistry } from "effect/reactivity";
import { DesktopServerExposure } from "../backend/DesktopServerExposure.ts";
import * as Cli from "./cli.ts";
import * as Editors from "./editors.ts";
import * as References from "./references.ts";
import * as PrivateInput from "./privateInput.ts";
import * as Library from "./library.ts";
import * as Providers from "./providers.ts";
import * as Browser from "./browser.ts";
import * as Network from "./network.ts";
import * as Moves from "./moves.ts";
import * as Peers from "./peers.ts";
import * as Tasks from "./tasks.ts";
import * as Workflows from "./workflows.ts";
import * as Preferences from "./preferences.ts";
import * as Imports from "./imports.ts";
import * as Linked from "./linked.ts";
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
import { DEFAULT_MODEL_BY_PROVIDER, isListedThreadLineage } from "@t3tools/contracts";
import * as Deferred from "effect/Deferred";
import type {
  EnvironmentId,
  ProjectId,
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
import * as Forge from "./forge.ts";
import * as ServerUpdate from "./serverUpdate.ts";
import * as ProjectScripts from "./projectScripts.ts";
import * as Bots from "./bots.ts";
import * as Keybindings from "./keybindings.ts";
import * as McpServers from "./mcpServers.ts";
import * as StorageSettings from "./storageSettings.ts";
import * as Diagnostics from "./diagnostics.ts";
import * as DraftDefaults from "./draftDefaults.ts";
import * as Themes from "./themes.ts";
import * as Usage from "./usage.ts";
import * as Review from "./review.ts";
import * as Attachments from "./attachments.ts";
import * as Media from "./media.ts";
import * as Files from "./files.ts";
import * as FileLinks from "./fileLinks.ts";
import * as Terminal from "./terminal.ts";
import * as Commands from "./commands.ts";
import { timeline } from "./timeline.ts";
import { makeNotifications } from "./notifications.ts";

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
    previewModel:
      provider.models.find((model) => model.isDefault)?.slug ??
      provider.models[0]?.slug ??
      DEFAULT_MODEL_BY_PROVIDER[provider.driver],
    runtimeModes: provider.supportedRuntimeModes,
  }));
}

export const session = Effect.fn("Armada.session")(function* (
  target: PrimaryConnectionTarget,
  input: Queue.Dequeue<Commands.Request>,
  output: Queue.Enqueue<object>,
  webOrigin: string | undefined,
  resume: EnvironmentId | null | undefined,
  popout: boolean,
) {
  let active = target.environmentId;
  if (resume && resume !== active) {
    const registry = yield* EnvironmentRegistry.EnvironmentRegistry;
    const entry = (yield* SubscriptionRef.get(registry.entries)).get(resume);
    if (Connections.resolveSwitch(entry) === undefined) active = resume;
    else if (popout) {
      yield* Queue.offer(output, {
        type: "fatal",
        message: "This environment is no longer available.",
      });
      return yield* Effect.never;
    } else
      yield* Queue.offer(output, {
        type: "environmentChanged",
        environmentId: active,
        primary: true,
      });
  }
  yield* Connections.observe(output).pipe(Effect.forkScoped);
  const updateOutdated = yield* ServerUpdate.outdated(output);
  while (true) {
    const selected = yield* workspace(
      active,
      target.environmentId,
      input,
      output,
      active === target.environmentId ? webOrigin : undefined,
      popout,
      updateOutdated,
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
  input: Queue.Dequeue<Commands.Request>,
  output: Queue.Enqueue<object>,
  webOrigin: string | undefined,
  popout: boolean,
  updateOutdated: Effect.Success<ReturnType<typeof ServerUpdate.outdated>>,
) {
  const registry = yield* EnvironmentRegistry.EnvironmentRegistry;
  const next = yield* Deferred.make<{ environmentId: EnvironmentId; id: number }>();
  const clients = yield* makeClients(environmentId, output);
  const { auth } = clients;
  const editors = yield* Editors.make(clients, primary);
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
  const library = yield* Library.make(clients);
  const moves = Moves.make(clients);
  const peers = Peers.make(clients);
  const tasks = Tasks.make(clients);
  const workflows = Workflows.make(clients);
  const preferences = Preferences.make(clients);
  const imports = Imports.make(clients);
  const providerSettings = Providers.make(clients, primary);
  const browser = Browser.make(clients, primary);
  const terminal = Terminal.make(clients);
  const forge = Forge.make(clients);
  const review = Review.make(clients);
  const serverUpdate = ServerUpdate.make(clients);
  const projectScripts = ProjectScripts.make(clients, terminal);
  const bots = Bots.make(clients);
  const keybindings = Keybindings.make(clients, primary);
  const mcpServers = McpServers.make(clients);
  const storageSettings = StorageSettings.make(clients);
  const diagnostics = Diagnostics.make(clients);
  const themes = Themes.make(clients, primary);
  const usage = Usage.make(clients);
  const selected = yield* SubscriptionRef.make<ThreadId | null>(null);
  const draftProject = yield* SubscriptionRef.make<ProjectId | null>(null);
  const draftDefaults = DraftDefaults.make(clients, library.projectHasThreads);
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
  const handle = Effect.fn("Armada.handle")(function* (packet: Commands.Request) {
    const { id, command } = packet;
    if (!Connections.addressedTo(packet, environmentId, primary)) {
      yield* send({ type: "result", id, error: "The selected environment changed. Try again." });
      return;
    }
    if (command.action === "connections") {
      if (popout && command.request.type !== "retry") {
        yield* send({ type: "result", id, error: "Manage connections in the main window." });
        return;
      }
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
    if (command.action === "serverUpdate") {
      if (popout)
        yield* send({
          type: "serverUpdate",
          id,
          environmentId,
          error: "Update in the main window.",
        });
      else if (command.request.type === "updateOutdated")
        yield* updateOutdated(id, command.request.environmentId);
      else if (command.request.environmentId !== environmentId)
        yield* send({
          type: "serverUpdate",
          id,
          environmentId: command.request.environmentId,
          error: "Switch to this environment to update its server.",
        });
      else yield* clients.watch(id, serverUpdate.update(id));
      return;
    }
    if (command.action === "projectScripts") {
      yield* clients.watch(id, projectScripts.handle(id, command.request));
      return;
    }
    if (command.action === "bots") {
      yield* clients.watch(id, bots.handle(id, command.request));
      return;
    }
    if (command.action === "keybindings") {
      yield* clients.watch(id, keybindings.handle(id, command.request));
      return;
    }
    if (command.action === "mcpServers") {
      yield* clients.watch(id, mcpServers(id, command.request));
      return;
    }
    if (command.action === "storageSettings") {
      yield* clients.watch(id, storageSettings(id, command.request));
      return;
    }
    if (command.action === "diagnostics") {
      yield* clients.watch(id, diagnostics(id, command.request));
      return;
    }
    if (command.action === "usage") {
      yield* clients.watch(id, usage(id, command.request.days));
      return;
    }
    if (command.action === "editors") {
      yield* clients.watch(id, editors(id, command.request));
      return;
    }
    if (command.action === "cli") {
      yield* clients.watch(
        id,
        Stream.fromEffect(Cli.handle(id, command.request, !popout && environmentId === primary)),
      );
      return;
    }
    if (command.action === "reference") {
      yield* clients.watch(id, Stream.fromEffect(References.resolve(clients, id, command.request)));
      return;
    }
    if (command.action === "privateInput") {
      yield* clients.watch(
        id,
        Stream.fromEffect(PrivateInput.handle(clients, id, command.request)),
      );
      return;
    }
    if (command.action === "library") return yield* library.handle(id, command.request);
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
    if (command.action === "move") {
      yield* clients.watch(id, moves(id, command.request));
      return;
    }
    if (command.action === "linked") {
      yield* clients.watch(id, Linked.handle(clients, id, command.request, popout));
      return;
    }
    if (command.action === "imports") {
      yield* clients.watch(id, imports(id, command.request));
      return;
    }
    if (command.action === "preferences") {
      yield* clients.watch(id, preferences(id, command.request));
      return;
    }
    if (command.action === "workflows") {
      yield* clients.watch(id, workflows(id, command.request));
      return;
    }
    if (command.action === "tasks") {
      yield* clients.watch(id, tasks(id, command.request));
      return;
    }
    if (command.action === "peers") {
      yield* clients.watch(id, peers(id, command.request));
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
      library.select(command.threadId);
      yield* SubscriptionRef.set(selected, command.threadId);
      yield* SubscriptionRef.set(
        draftProject,
        command.threadId === null ? (command.projectId ?? null) : null,
      );
      return;
    }
    if (command.action === "release") {
      yield* clients.release(command.watchId);
      return;
    }
    if (command.action === "prepareDrop") {
      yield* clients.watch(
        id,
        Stream.fromEffect(
          Attachments.prepareDrop(command.paths, environmentId === primary).pipe(
            Effect.map((paths) => ({ type: "droppedPaths", id, ...paths })),
          ),
        ),
      );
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
    if (command.action === "forge") {
      yield* clients.watch(id, forge(id, command));
      return;
    }
    if (command.action === "review") {
      yield* clients.watch(id, review(id, command.request));
      return;
    }
    if (command.action === "openPath") {
      yield* clients.watch(id, Stream.fromEffect(FileLinks.follow(clients, id, command.input)));
      return;
    }
    if (
      command.action === "attachment" ||
      command.action === "exportPlan" ||
      command.action === "toolImage" ||
      command.action === "inlineImage" ||
      command.action === "filePreview"
    ) {
      yield* clients.watch(id, Stream.fromEffect(Media.handle(clients, id, command)));
      return;
    }
    if (command.action === "files") {
      yield* clients.watch(id, Stream.fromEffect(Files.handle(clients, id, command.request)));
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
        const result = yield* threads.loadEarlier(
          { environmentId, threadId: command.threadId },
          {
            throughEntryId: command.throughEntryId,
            runId: command.runId,
            detach: command.throughEntryId !== undefined,
            gapSeamItemId: command.gapSeamItemId,
            workAnchorId: command.workAnchorId,
          },
        );
        return result._tag === "error" ? { error: result.message } : {};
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
      command.action === "history" ||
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
  const projectEvents = shells
    .changes(environmentId)
    .pipe(
      Stream.runForEach((state) =>
        state.status === "live" && Option.isSome(state.snapshot)
          ? observeThreads(state.snapshot.value)
          : notifications.pause,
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
      popout ? Effect.void : projectEvents,
      Stream.runForEach(library.events, send),
      popout ? Effect.void : Stream.runForEach(notifications.events, send),
      serverEvents,
      SubscriptionRef.changes(draftProject).pipe(
        Stream.switchMap((projectId) =>
          projectId === null ? Stream.empty : draftDefaults(projectId),
        ),
        Stream.runForEach(send),
      ),
      Stream.runForEach(serverUpdate.observe, send),
      Stream.runForEach(projectScripts.observe, send),
      Stream.runForEach(bots.observe, send),
      Stream.runForEach(keybindings.observe, send),
      Stream.runForEach(themes, send),
      Queue.take(input).pipe(Effect.flatMap(handle), Effect.forever),
    ],
    { concurrency: "unbounded", discard: true },
  );
  return yield* Effect.raceFirst(
    Deferred.await(next),
    observers.pipe(Effect.andThen(Effect.never)),
  );
});
