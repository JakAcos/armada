import type { EnvironmentSupervisor } from "@t3tools/client-runtime/connection";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import * as Operations from "@t3tools/client-runtime/operations";
import { createEnvironmentCatalogAtoms } from "@t3tools/client-runtime/state/connections";
import { presentThreadShell } from "@t3tools/client-runtime/state/models";
import { createEnvironmentPresentationAtoms } from "@t3tools/client-runtime/state/presentation";
import { isScratchProject } from "@t3tools/client-runtime/state/projects";
import {
  runEnvironmentCommand,
  runEnvironmentRpcCommand,
} from "@t3tools/client-runtime/state/runtime";
import { createEnvironmentSessionAtoms } from "@t3tools/client-runtime/state/session";
import { isThreadWorking } from "@t3tools/client-runtime/state/thread-inbox";
import { hasUnseenCompletion } from "@t3tools/client-runtime/state/thread-status";
import {
  AuthOrchestrationOperateScope,
  DEFAULT_MODEL_BY_PROVIDER,
  EnvironmentId,
  isListedThreadLineage,
  type ModelSelection,
  type OrchestrationV2ShellSnapshot,
  ProjectId,
  RuntimeMode,
  sessionGrantsScope,
  ThreadId,
  TrimmedNonEmptyString,
  WS_METHODS,
} from "@t3tools/contracts";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import * as SecureRandom from "effect/crypto/SecureRandom";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import { Bot, BOT_FILE, botFiles, botGroupId, decodeBot } from "./botFile.ts";
import type { Clients } from "./clients.ts";
import { addressOf } from "./connections.ts";

const Created = Schema.Struct({ projectId: ProjectId, workspaceRoot: TrimmedNonEmptyString });
const Request = Schema.Union([
  Schema.Struct({
    type: Schema.Literal("options"),
    environmentId: Schema.optionalKey(EnvironmentId),
  }),
  Schema.Struct({
    type: Schema.Literal("save"),
    id: Schema.optionalKey(Bot.fields.id),
    environmentId: EnvironmentId,
    name: Bot.fields.name,
    instructions: Bot.fields.instructions,
    projects: Bot.fields.projects,
    machines: Bot.fields.machines,
    runtimeMode: Schema.optionalKey(RuntimeMode),
    created: Schema.optionalKey(Created),
  }),
  Schema.Struct({
    type: Schema.Literals(["restart", "remove"]),
    id: Bot.fields.id,
    environmentId: EnvironmentId,
  }),
]);
export const Command = Schema.Struct({ action: Schema.Literal("bots"), request: Request });
type Request = typeof Request.Type;
type Save = Extract<Request, { type: "save" }>;

type Snapshot = Pick<OrchestrationV2ShellSnapshot, "projects" | "threads">;
type ThreadShell = Snapshot["threads"][number];
/** `null`: the project was read and is not a bot. Missing: not read yet. */
type Found = {
  bots: ReadonlyMap<string, Bot | null>;
  /** Connected machines whose projects were all read since they connected. */
  probed: ReadonlySet<EnvironmentId>;
};
type Machine = {
  environmentId: EnvironmentId;
  name: string;
  alwaysOn: boolean;
  connected: boolean;
  /** Still on its first attempt, so it may be connected in a moment. */
  pending: boolean;
  snapshot: Snapshot | null;
};

const key = (environmentId: EnvironmentId, projectId: ProjectId) =>
  `${environmentId}\n${projectId}`;
const READ_CONCURRENCY = 4;

/**
 * Shared by every window and environment switch, so switching machines neither reads every bot
 * again nor empties the list. Each project is read once per connection; a failed read waits for
 * the next one.
 */
const known = {
  found: { bots: new Map(), probed: new Set() } as Found,
  started: new Set<string>(),
  online: new Set<EnvironmentId>(),
  listeners: new Set<(found: Found) => void>(),
};
const change = (next: (found: Found) => Found) => {
  known.found = next(known.found);
  for (const listener of known.listeners) listener(known.found);
};
const remember = (environmentId: EnvironmentId, entries: ReadonlyArray<[ProjectId, Bot | null]>) =>
  change((found) => {
    const bots = new Map(found.bots);
    for (const [projectId, bot] of entries) bots.set(key(environmentId, projectId), bot);
    return { bots, probed: found.probed };
  });
const markProbed = (environmentId: EnvironmentId, done: boolean) =>
  change((found) => {
    const probed = new Set(found.probed);
    if (done) probed.add(environmentId);
    else probed.delete(environmentId);
    return { bots: found.bots, probed };
  });

// The operations ask for SecureRandom, which the environment's own runtime does not provide.
const onMachine = Effect.fn("Armada.bots.onMachine")(function* <A, E>(
  environmentId: EnvironmentId,
  effect: Effect.Effect<
    A,
    E,
    EnvironmentSupervisor.EnvironmentSupervisor | SecureRandom.SecureRandom
  >,
) {
  const random = yield* SecureRandom.SecureRandom;
  return yield* runEnvironmentCommand(
    environmentId,
    Effect.provideService(effect, SecureRandom.SecureRandom, random),
  );
});

class BotError extends Schema.TaggedError<BotError>()("BotError", { message: Schema.String }) {}

function status(environmentId: EnvironmentId, thread: ThreadShell) {
  const shell = presentThreadShell(environmentId, thread, null);
  return {
    working: isThreadWorking(shell),
    attention: thread.pendingRuntimeRequest !== null,
    unread: hasUnseenCompletion(shell),
    failed: thread.status === "failed",
  };
}

const listed = (thread: ThreadShell) =>
  thread.archivedAt === null &&
  thread.deletedAt === null &&
  isListedThreadLineage(thread.lineage) &&
  thread.delegatedFrom == null &&
  thread.handoff?.state !== "departed";

// Rows are rebuilt on every streamed token, so each snapshot's threads are indexed once.
const indexes = new WeakMap<
  ReadonlyArray<ThreadShell>,
  { byId: Map<ThreadId, ThreadShell>; byGroup: Map<string, ThreadShell[]> }
>();
function index(threads: ReadonlyArray<ThreadShell>) {
  const known = indexes.get(threads);
  if (known) return known;
  const byId = new Map<ThreadId, ThreadShell>();
  const byGroup = new Map<string, ThreadShell[]>();
  for (const thread of threads) {
    byId.set(thread.id, thread);
    const group = thread.group?.id;
    if (group && listed(thread)) byGroup.set(group, [...(byGroup.get(group) ?? []), thread]);
  }
  const value = { byId, byGroup };
  indexes.set(threads, value);
  return value;
}

/** Strongest first: CPUs, then memory; unknown last. */
const strength = (a: { cpus: number | null; memoryGb: number | null }) => [
  a.cpus ?? -1,
  a.memoryGb ?? -1,
];
const stronger = (
  a: { cpus: number | null; memoryGb: number | null },
  b: { cpus: number | null; memoryGb: number | null },
) => {
  const [ac, am] = strength(a);
  const [bc, bm] = strength(b);
  return bc! - ac! || bm! - am!;
};

export function make(clients: Clients) {
  const { runtime, registry, server, shells, peers, projects } = clients;
  const catalog = createEnvironmentCatalogAtoms(runtime);
  const { presentationsAtom } = createEnvironmentPresentationAtoms({
    catalogValueAtom: catalog.catalogValueAtom,
    stateAtom: catalog.stateAtom,
    serverConfigValueAtom: server.configValueAtom,
  });
  const sessions = createEnvironmentSessionAtoms(runtime);

  const found = Atom.make((get) => {
    const listener = (next: Found) => get.setSelf(next);
    known.listeners.add(listener);
    get.addFinalizer(() => known.listeners.delete(listener));
    return known.found;
  });

  const machines = Atom.make((get) => {
    const rows: Machine[] = [];
    const shown = [...get(presentationsAtom)].filter(([, { entry }]) => entry.enabled);
    for (const [environmentId, presentation] of shown) {
      const { entry } = presentation;
      const { label } = entry.target;
      // One computer can run two servers, such as T3 Code's and this app's, under the same name.
      const shared = shown.some(
        ([id, other]) => id !== environmentId && other.entry.target.label === label,
      );
      rows.push({
        environmentId,
        name: shared ? `${label} (${addressOf(entry) ?? "this app"})` : label,
        alwaysOn: presentation.serverConfig?.environment.alwaysOn !== false,
        connected: presentation.connection.phase === "connected",
        pending: presentation.connection.phase === "connecting",
        snapshot: Option.getOrNull(get(shells.stateValueAtom(environmentId)).snapshot),
      });
    }
    return rows;
  });
  const writable = (get: Atom.AtomContext, environmentId: EnvironmentId) => {
    const auth = get(sessions.sessionStateValueAtom(environmentId));
    return (
      !!auth &&
      sessionGrantsScope(auth, AuthOrchestrationOperateScope) &&
      get(clients.writeFile.permissionAtom(environmentId))
    );
  };

  const readBot = (environmentId: EnvironmentId, workspaceRoot: string) =>
    runEnvironmentRpcCommand(environmentId, WS_METHODS.projectsReadFile, {
      cwd: workspaceRoot,
      relativePath: BOT_FILE,
      allowMissing: true,
    }).pipe(
      Effect.timeout("15 seconds"),
      Effect.map((file) =>
        file.exists === false || file.truncated ? null : Option.getOrNull(decodeBot(file.contents)),
      ),
    );

  const probe = Effect.fn("Armada.bots.probe")(function* (
    environmentId: EnvironmentId,
    list: ReadonlyArray<{ id: ProjectId; workspaceRoot: string }>,
  ) {
    const fresh = list.filter((project) => !known.started.has(key(environmentId, project.id)));
    for (const project of fresh) known.started.add(key(environmentId, project.id));
    const read = yield* Effect.forEach(
      fresh,
      (project) =>
        readBot(environmentId, project.workspaceRoot).pipe(
          Effect.map((bot) => [[project.id, bot] as [ProjectId, Bot | null]]),
          Effect.orElseSucceed(() => []),
          // A switch that ends this window's loop leaves the read to the next one.
          Effect.onInterrupt(() =>
            Effect.sync(() => known.started.delete(key(environmentId, project.id))),
          ),
        ),
      { concurrency: READ_CONCURRENCY },
    );
    remember(environmentId, read.flat());
  });

  // A window's atoms start empty, so nothing is shown until its connections are known again.
  const loaded = Atom.make(
    (get) =>
      get(catalog.catalogValueAtom).isReady &&
      get(machines).every(
        (machine) => !machine.pending && (!machine.connected || machine.snapshot !== null),
      ),
  );
  const targets = Atom.make((get) =>
    !get(loaded)
      ? null
      : get(machines).flatMap(({ environmentId, connected, snapshot }) =>
          connected
            ? [
                {
                  environmentId,
                  projects:
                    snapshot?.projects
                      .filter((project) => project.archivedAt == null)
                      .map(({ id, workspaceRoot }) => ({ id, workspaceRoot })) ?? null,
                },
              ]
            : [],
        ),
  );
  const probing = AtomRegistry.toStream(registry, targets).pipe(
    Stream.filter((list) => list !== null),
    Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
    Stream.runForEach((list) => {
      const now = new Set(list.map((entry) => entry.environmentId));
      for (const environmentId of now) {
        if (known.online.has(environmentId)) continue;
        for (const id of known.started)
          if (id.startsWith(environmentId + "\n")) known.started.delete(id);
        markProbed(environmentId, false);
      }
      known.online = now;
      return Effect.forEach(
        list,
        ({ environmentId, projects }) =>
          projects === null
            ? Effect.void
            : probe(environmentId, projects).pipe(
                Effect.andThen(Effect.sync(() => markProbed(environmentId, true))),
              ),
        { concurrency: "unbounded", discard: true },
      );
    }),
  );

  /** Every bot whose folder is an unarchived project on a machine this app knows. */
  const located = Atom.make((get) => {
    const { bots } = get(found);
    return get(machines).flatMap((machine) =>
      (machine.snapshot?.projects ?? []).flatMap((project) => {
        const bot =
          project.archivedAt == null ? bots.get(key(machine.environmentId, project.id)) : null;
        return bot ? [{ bot, machine, project }] : [];
      }),
    );
  });

  const view = Atom.make((get) => {
    if (!get(loaded)) return null;
    const all = get(machines);
    const { probed } = get(found);
    return {
      type: "bots",
      ready: all.every((machine) => !machine.connected || probed.has(machine.environmentId)),
      bots: get(located).map(({ bot, machine, project }) => {
        const home = machine.snapshot ? index(machine.snapshot.threads) : null;
        const chat = home?.byId.get(bot.threadId);
        const live = chat !== undefined && chat.archivedAt === null && chat.deletedAt === null;
        const group = botGroupId(bot);
        const threads = all.flatMap((other) => {
          if (!other.snapshot) return [];
          const titles = new Map(other.snapshot.projects.map((p) => [p.id, p.title]));
          return (index(other.snapshot.threads).byGroup.get(group) ?? [])
            .filter(
              (thread) =>
                !(other.environmentId === machine.environmentId && thread.id === bot.threadId),
            )
            .map((thread) => ({
              createdAt: DateTime.toEpochMillis(thread.createdAt),
              row: {
                environmentId: other.environmentId,
                environment: other.name,
                projectId: thread.projectId,
                project: titles.get(thread.projectId) ?? "Removed project",
                threadId: thread.id,
                title: thread.title,
                ...status(other.environmentId, thread),
                settled: thread.settledAt !== null,
              },
            }));
        });
        // By start, not by update: a running thread updates on every token.
        threads.sort((a, b) => b.createdAt - a.createdAt);
        return {
          id: bot.id,
          name: bot.name,
          instructions: bot.instructions,
          environmentId: machine.environmentId,
          environment: machine.name,
          projectId: project.id,
          workspaceRoot: project.workspaceRoot,
          threadId: bot.threadId,
          chat: live ? "ready" : "missing",
          writable: writable(get, machine.environmentId),
          ...(live
            ? status(machine.environmentId, chat)
            : { working: false, attention: false, unread: false, failed: false }),
          projects: bot.projects,
          machines: bot.machines,
          work: threads.map(({ row }) => row),
        };
      }),
    };
  });
  const observe = Stream.merge(
    Stream.fromEffect(probing).pipe(Stream.drain),
    AtomRegistry.toStream(registry, view).pipe(
      Stream.filter((value) => value !== null),
      Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
    ),
  );

  const options = (requested: EnvironmentId | undefined) => {
    const resources = (environmentId: EnvironmentId, get: Atom.AtomContext) => {
      const result = get(server.hostResources({ environmentId, input: {} }));
      const value = AsyncResult.isSuccess(result) ? result.value : null;
      return {
        cpus: value?.cpuCount || null,
        memoryGb: value?.totalMemoryBytes
          ? Math.round((value.totalMemoryBytes / 1024 ** 3) * 10) / 10
          : null,
      };
    };
    const atom = Atom.make((get) => {
      const { bots } = get(found);
      const all = get(machines);
      const connected = all.filter((machine) => machine.connected);
      // Until every connection and its permissions are known, a home could still appear.
      if (
        !get(loaded) ||
        connected.some(
          (machine) => get(sessions.sessionStateValueAtom(machine.environmentId)) === null,
        )
      )
        return null;
      const measured = connected.map((machine) => ({
        ...machine,
        ...resources(machine.environmentId, get),
        mayHost:
          writable(get, machine.environmentId) &&
          get(projects.createNew.permissionAtom(machine.environmentId)),
      }));
      measured.sort(stronger);
      const homes = measured.filter((machine) => machine.mayHost);
      const home =
        requested ?? (homes.find((machine) => machine.alwaysOn) ?? homes[0])?.environmentId ?? null;
      const notes: string[] = [];
      if (home === null) notes.push("Connect a machine where this app may create projects.");
      const links = home === null ? null : get(peers.list({ environmentId: home, input: {} }));
      const linked = new Set(
        links && AsyncResult.isSuccess(links)
          ? links.value.links
              .filter((link) => link.status !== "expired")
              .map((link) => link.environmentId)
          : [],
      );
      if (links && AsyncResult.isInitial(links)) return null;
      if (links && AsyncResult.isFailure(links))
        notes.push("Could not read the home machine's links, so only it can run work.");

      const merged = new Map<
        string,
        {
          title: string;
          repository: string | null;
          places: { environmentId: EnvironmentId; projectId: ProjectId }[];
        }
      >();
      for (const machine of connected) {
        const scratch = get(server.configValueAtom(machine.environmentId))?.scratchWorkspaceRoot;
        for (const project of machine.snapshot?.projects ?? []) {
          if (project.archivedAt != null || isScratchProject(project, scratch)) continue;
          if (bots.get(key(machine.environmentId, project.id))) continue;
          const repository = project.repositoryIdentity?.canonicalKey ?? null;
          const id = repository ?? key(machine.environmentId, project.id);
          const place = { environmentId: machine.environmentId, projectId: project.id };
          const entry = merged.get(id);
          if (entry) entry.places.push(place);
          else merged.set(id, { title: project.title, repository, places: [place] });
        }
      }
      return {
        home: home ?? "",
        homes: homes.map(({ environmentId, name }) => ({ environmentId, name })),
        machines: measured.map(({ environmentId, name, cpus, memoryGb }) => ({
          environmentId,
          name,
          access:
            environmentId === home ? "home" : linked.has(environmentId) ? "linked" : "unlinked",
          cpus,
          memoryGb,
        })),
        projects: [...merged.values()].sort((a, b) => a.title.localeCompare(b.title)),
        notes,
      };
    });
    return AtomRegistry.toStream(registry, atom).pipe(
      Stream.filter((value) => value !== null),
      Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
    );
  };

  const fail = (message: string) => Effect.fail(new BotError({ message }));
  const snapshotOf = (environmentId: EnvironmentId) =>
    Option.getOrNull(registry.get(shells.stateValueAtom(environmentId)).snapshot);

  const locate = Effect.fn("Armada.bots.locate")(function* (
    environmentId: EnvironmentId,
    id: string,
  ) {
    const lookup = () =>
      registry
        .get(located)
        .find((entry) => entry.machine.environmentId === environmentId && entry.bot.id === id);
    const hit = lookup();
    if (hit) return hit;
    yield* probe(
      environmentId,
      (snapshotOf(environmentId)?.projects ?? []).filter((project) => project.archivedAt == null),
    );
    return lookup() ?? (yield* fail("This bot is no longer on that machine."));
  });

  const writeFiles = Effect.fn("Armada.bots.writeFiles")(function* (
    environmentId: EnvironmentId,
    workspaceRoot: string,
    bot: Bot,
  ) {
    for (const file of botFiles(bot, environmentId)) {
      const write = runEnvironmentRpcCommand(environmentId, WS_METHODS.projectsWriteFile, {
        cwd: workspaceRoot,
        relativePath: file.relativePath,
        contents: file.contents,
        ...(file.createOnly ? { createOnly: true } : {}),
      });
      if (!file.createOnly) {
        yield* write;
        continue;
      }
      // The bot's own notes are never replaced: createOnly fails when the file is there.
      yield* write.pipe(
        Effect.catch((cause) =>
          runEnvironmentRpcCommand(environmentId, WS_METHODS.projectsReadFile, {
            cwd: workspaceRoot,
            relativePath: file.relativePath,
            allowMissing: true,
          }).pipe(
            Effect.flatMap((read) => (read.exists === false ? Effect.fail(cause) : Effect.void)),
          ),
        ),
      );
    }
  });

  /** Turns on thread groups where the bot's threads run; what could not be changed is returned. */
  const enableGroups = Effect.fn("Armada.bots.enableGroups")(function* (
    home: EnvironmentId,
    machinesInBot: ReadonlyArray<{ environmentId: EnvironmentId; name: string }>,
  ) {
    const all = registry.get(machines);
    const wanted = [
      { environmentId: home, name: all.find((m) => m.environmentId === home)?.name ?? "home" },
      ...machinesInBot.filter(
        (machine) =>
          machine.environmentId !== home &&
          all.some((m) => m.environmentId === machine.environmentId && m.connected),
      ),
    ];
    const missed: string[] = [];
    for (const machine of wanted) {
      if (registry.get(server.threadGroupsEnabledAtom(machine.environmentId))) continue;
      const input = { patch: { threadGroupsEnabled: true } };
      const changed =
        registry.get(server.updateSettings.permissionAtom(machine.environmentId, input)) &&
        (yield* server.updateSettings
          .run(registry, { environmentId: machine.environmentId, input })
          .pipe(
            Effect.as(true),
            Effect.orElseSucceed(() => false),
          ));
      if (!changed) missed.push(machine.name);
    }
    return missed;
  });

  const modelFor = (environmentId: EnvironmentId): ModelSelection | null => {
    const config = registry.get(server.configValueAtom(environmentId));
    if (!config) return null;
    if (config.settings.defaultModelSelection) return config.settings.defaultModelSelection;
    const provider =
      config.providers.find((entry) => entry.enabled && entry.status === "ready") ??
      config.providers.find((entry) => entry.enabled && entry.installed);
    if (!provider) return null;
    const model =
      provider.models.find((entry) => entry.isDefault)?.slug ??
      provider.models[0]?.slug ??
      DEFAULT_MODEL_BY_PROVIDER[provider.driver];
    return model ? { instanceId: provider.instanceId, model } : null;
  };

  const startChat = Effect.fn("Armada.bots.startChat")(function* (
    environmentId: EnvironmentId,
    projectId: ProjectId,
    bot: Bot,
    runtimeMode: RuntimeMode | undefined,
  ) {
    const config = registry.get(server.configValueAtom(environmentId));
    const modelSelection = modelFor(environmentId);
    if (!config || !modelSelection)
      return yield* fail("The home machine has no agent to chat with.");
    yield* onMachine(
      environmentId,
      Effect.gen(function* () {
        yield* Operations.createThread({
          threadId: bot.threadId,
          projectId,
          title: bot.name,
          modelSelection,
          runtimeMode: runtimeMode ?? config.settings.defaultRuntimeMode,
          interactionMode: "default",
          branch: null,
          worktreePath: null,
        });
        yield* Operations.setThreadGroup({
          threadId: bot.threadId,
          group: { id: botGroupId(bot), name: bot.name },
        });
        yield* Operations.pinThread({ threadId: bot.threadId });
      }),
    );
    // The window opens the chat on this reply, and a thread its list lacks opens as a blank draft.
    yield* AtomRegistry.toStream(registry, shells.stateValueAtom(environmentId)).pipe(
      Stream.filter(({ snapshot }) =>
        Option.exists(snapshot, ({ threads }) => threads.some(({ id }) => id === bot.threadId)),
      ),
      Stream.take(1),
      Stream.runDrain,
      Effect.timeoutOption("5 seconds"),
    );
  });

  const warning = (missed: ReadonlyArray<string>) =>
    missed.length === 0
      ? {}
      : {
          warning: `Could not turn on thread groups on ${missed.join(", ")}, so work started there will not show under this bot.`,
        };

  const create = Effect.fn("Armada.bots.create")(function* (request: Save) {
    const { environmentId } = request;
    const random = yield* SecureRandom.SecureRandom;
    const missed = yield* enableGroups(environmentId, request.machines);
    const created =
      request.created ??
      (yield* projects.createNew.run(registry, { environmentId, input: { name: request.name } }));
    const place = { projectId: created.projectId, workspaceRoot: created.workspaceRoot };
    return yield* Effect.gen(function* () {
      // A retry keeps the id and chat the first attempt may already have written.
      const earlier = request.created
        ? yield* readBot(environmentId, place.workspaceRoot).pipe(Effect.orElseSucceed(() => null))
        : null;
      const bot: Bot = {
        version: 1,
        id: earlier?.id ?? (yield* random.uuidV4()).replaceAll("-", "").slice(0, 16),
        threadId: earlier?.threadId ?? ThreadId.make(yield* random.uuidV4()),
        name: request.name,
        instructions: request.instructions,
        projects: request.projects,
        machines: request.machines,
      };
      yield* writeFiles(environmentId, place.workspaceRoot, bot);
      remember(environmentId, [[place.projectId, bot]]);
      const existing = snapshotOf(environmentId)?.threads.some((t) => t.id === bot.threadId);
      if (!existing) yield* startChat(environmentId, place.projectId, bot, request.runtimeMode);
      return {
        saved: { id: bot.id, environmentId, projectId: place.projectId, threadId: bot.threadId },
        ...warning(missed),
      };
    }).pipe(
      Effect.catch((cause) =>
        Effect.succeed({
          error: thrownErrorMessage(cause) ?? "Could not finish making the bot.",
          created: place,
        }),
      ),
    );
  });

  const update = Effect.fn("Armada.bots.update")(function* (request: Save & { id: string }) {
    const { environmentId } = request;
    const { bot: current, project } = yield* locate(environmentId, request.id);
    const missed = yield* enableGroups(environmentId, request.machines);
    const bot: Bot = {
      ...current,
      name: request.name,
      instructions: request.instructions,
      projects: request.projects,
      machines: request.machines,
    };
    yield* writeFiles(environmentId, project.workspaceRoot, bot);
    remember(environmentId, [[project.id, bot]]);
    if (bot.name !== current.name) {
      yield* onMachine(
        environmentId,
        Effect.gen(function* () {
          yield* Operations.updateProject({ projectId: project.id, title: bot.name });
          if (snapshotOf(environmentId)?.threads.some((t) => t.id === bot.threadId))
            yield* Operations.updateThreadMetadata({ threadId: bot.threadId, title: bot.name });
        }),
      );
      const id = botGroupId(bot);
      const group = { id, name: bot.name };
      // Best effort: a thread that moved group since this client saw it keeps its new group.
      yield* Effect.forEach(
        registry.get(machines).filter((machine) => machine.connected),
        (machine) =>
          Effect.forEach(
            (machine.snapshot?.threads ?? []).filter((thread) => thread.group?.id === id),
            (thread) =>
              onMachine(
                machine.environmentId,
                Operations.setThreadGroup({
                  threadId: thread.id,
                  group,
                  expectedGroup: thread.group ?? null,
                }),
              ).pipe(Effect.ignore),
            { discard: true },
          ),
        { concurrency: "unbounded", discard: true },
      );
    }
    return {
      saved: { id: bot.id, environmentId, projectId: project.id, threadId: bot.threadId },
      ...warning(missed),
    };
  });

  const restart = Effect.fn("Armada.bots.restart")(function* (
    environmentId: EnvironmentId,
    id: string,
  ) {
    const { bot, project } = yield* locate(environmentId, id);
    const saved = { id: bot.id, environmentId, projectId: project.id };
    const revived = yield* onMachine(
      environmentId,
      Operations.unarchiveThread({ threadId: bot.threadId }).pipe(
        Effect.andThen(Operations.pinThread({ threadId: bot.threadId })),
      ),
    ).pipe(
      Effect.as(true),
      Effect.orElseSucceed(() => false),
    );
    if (revived) return { saved: { ...saved, threadId: bot.threadId } };
    const random = yield* SecureRandom.SecureRandom;
    const next: Bot = { ...bot, threadId: ThreadId.make(yield* random.uuidV4()) };
    yield* startChat(environmentId, project.id, next, undefined);
    yield* writeFiles(environmentId, project.workspaceRoot, next);
    remember(environmentId, [[project.id, next]]);
    return { saved: { ...saved, threadId: next.threadId } };
  });

  const remove = Effect.fn("Armada.bots.remove")(function* (
    environmentId: EnvironmentId,
    id: string,
  ) {
    const { bot, project } = yield* locate(environmentId, id);
    yield* onMachine(
      environmentId,
      Effect.gen(function* () {
        if (
          snapshotOf(environmentId)?.threads.some(
            (t) => t.id === bot.threadId && t.archivedAt === null,
          )
        )
          yield* Operations.archiveThread({ threadId: bot.threadId });
        yield* Operations.updateProject({ projectId: project.id, archived: true });
      }),
    );
    return { removed: true };
  });

  const perform = Effect.fn("Armada.bots.perform")(function* (
    request: Exclude<Request, { type: "options" }>,
  ) {
    switch (request.type) {
      case "save":
        return request.id === undefined
          ? yield* create(request)
          : yield* update({ ...request, id: request.id });
      case "restart":
        return yield* restart(request.environmentId, request.id);
      case "remove":
        return yield* remove(request.environmentId, request.id);
    }
  });

  const handle = (id: number, request: Request) => {
    const failure = (cause: unknown) =>
      Stream.make({
        type: "bot",
        id,
        error: thrownErrorMessage(cause) ?? "Could not change the bot.",
      });
    if (request.type === "options")
      return options(request.environmentId).pipe(
        Stream.map((value) => ({ type: "bot", id, options: value })),
        Stream.catch(failure),
      );
    return Stream.fromEffect(perform(request)).pipe(
      Stream.map((result) => ({ type: "bot", id, ...result })),
      Stream.catch(failure),
    );
  };
  return { observe, handle };
}
