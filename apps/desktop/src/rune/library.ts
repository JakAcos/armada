import { EnvironmentRegistry } from "@t3tools/client-runtime/connection";
import * as SubscriptionRef from "effect/SubscriptionRef";
import { threadCanChangeProject } from "@t3tools/client-runtime/state/peerLinks";
import { isScratchProject } from "@t3tools/client-runtime/state/projects";
import { createEnvironmentSessionAtoms } from "@t3tools/client-runtime/state/session";
import {
  canSnooze,
  effectiveSnoozed,
  isIndefiniteSnooze,
  isThreadWokeUnseen,
  threadWokeAt,
} from "@t3tools/client-runtime/state/thread-settled";
import { threadKey } from "@t3tools/client-runtime/state/entities";
import { presentThreadShell } from "@t3tools/client-runtime/state/models";
import { createOrchestrationEnvironmentAtoms } from "@t3tools/client-runtime/state/orchestration";
import { hasUnseenCompletion } from "@t3tools/client-runtime/state/thread-status";
import {
  createThreadSearchResultsAtomFamily,
  makeThreadSearchKey,
  threadTitleMatchesQuery,
} from "@t3tools/client-runtime/state/thread-search";
import {
  createEnvironmentThreadStateAtoms,
  createEnvironmentThreadDetailAtoms,
  createOlderSettledThreadAtoms,
  createThreadFamilyAtoms,
  hiddenThreadKeys,
  unloadedOlderSettledCount,
} from "@t3tools/client-runtime/state/threads";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  AuthOrchestrationOperateScope,
  AuthProvidersManageScope,
  sessionGrantsScope,
  type EnvironmentId,
  type OrchestrationV2ShellSnapshot,
  type ProjectId,
  OrchestrationV2SearchThreadInput,
  OrchestrationV2GetTurnItemInput,
  ThreadId,
  TrimmedNonEmptyString,
  THREAD_SEARCH_QUERY_MAX_LENGTH,
  isListedThreadLineage,
} from "@t3tools/contracts";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";
import * as Links from "./links.ts";
import { offersLinkedEnvironments } from "@t3tools/client-runtime/link-request";
import * as Moves from "./moves.ts";
import * as PrivateInput from "./privateInput.ts";
import * as Relationships from "./relationships.ts";
import { content, timeline } from "./timeline.ts";

export const Command = Schema.Struct({
  action: Schema.Literal("library"),
  request: Schema.Union([
    Schema.Struct({ type: Schema.Literal("copyLink"), threadId: ThreadId }),
    Schema.Struct({ type: Schema.Literal("inspectLink"), source: Links.Source }),
    Schema.Struct({ type: Schema.Literal("archives") }),
    Schema.Struct({ type: Schema.Literal("older") }),
    Schema.Struct({ type: Schema.Literal("search"), query: TrimmedNonEmptyString }),
    Schema.Struct({ type: Schema.Literal("activity"), input: OrchestrationV2GetTurnItemInput }),
    Schema.Struct({ type: Schema.Literal("find"), input: OrchestrationV2SearchThreadInput }),
    Schema.Struct({
      type: Schema.Literals(["family", "relations", "preview"]),
      threadId: ThreadId,
    }),
  ]),
});

type Rows = Pick<OrchestrationV2ShellSnapshot, "projects" | "threads">;

function rows(
  environmentId: EnvironmentId,
  snapshot: Rows,
  hidden: ReadonlySet<string>,
  now?: string,
  scratchRoot?: string,
) {
  return {
    projects: snapshot.projects.map(
      ({ id, title, workspaceRoot, defaultModelSelection, pinnedAt, archivedAt }) => ({
        id,
        title,
        workspaceRoot,
        scratch: isScratchProject({ workspaceRoot }, scratchRoot),
        defaultModelSelection,
        pinned: pinnedAt != null,
        archived: archivedAt != null,
      }),
    ),
    threads: snapshot.threads.map((thread) => {
      const shell = presentThreadShell(environmentId, thread, null);
      const snoozed = now && effectiveSnoozed(shell, { now });
      const woke =
        now !== undefined &&
        shell.lastVisitedAt !== undefined &&
        isThreadWokeUnseen({
          wokeAt: threadWokeAt(shell, { now }),
          settled: shell.settledOverride === "settled",
          lastVisitedAt: shell.lastVisitedAt,
          latestRunCompletedAt: shell.latestRun?.completedAt ?? null,
        });
      return {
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
        ...Moves.movement(shell),
        changeProject: threadCanChangeProject(shell),
        changeDirectory: thread.lineage.relationshipToParent !== "subagent",
        canSnooze: now !== undefined && canSnooze(shell, { now }),
        snoozedUntil:
          snoozed && thread.snoozedUntil ? DateTime.toEpochMillis(thread.snoozedUntil) : null,
        woke,
        attention: thread.pendingRuntimeRequest !== null,
        unread: woke || hasUnseenCompletion(shell),
        hidden: hidden.has(threadKey({ environmentId, threadId: thread.id })),
        listed:
          isListedThreadLineage(thread.lineage) &&
          thread.delegatedFrom == null &&
          thread.handoff?.state !== "departed",
        parent: thread.lineage.parentThreadId,
        tags: thread.tags,
        group: thread.group,
        error: thread.lastError,
      };
    }),
  };
}

export const make = Effect.fn("Armada.library")(function* (clients: Clients) {
  const { environmentId, runtime, registry } = clients;
  const environments = yield* EnvironmentRegistry.EnvironmentRegistry;
  const detail = createEnvironmentThreadDetailAtoms(
    createEnvironmentThreadStateAtoms(runtime).stateAtom,
  );
  const { shells } = clients;
  const session = createEnvironmentSessionAtoms(runtime).sessionStateValueAtom(environmentId);
  const writeSettings = clients.server.updateSettings.permissionAtom(environmentId);
  const writeFile = clients.writeFile.permissionAtom(environmentId);
  const groups = clients.server.threadGroupsEnabledAtom(environmentId);
  const workspaceMoves = Atom.map(
    clients.server.configValueAtom(environmentId),
    (config) => config?.environment.capabilities.threadWorkspaceMoves === true,
  );
  const relocate = clients.projects.moveThreadWorkspace.permissionAtom(environmentId);
  const promote = clients.projects.createFromThread.permissionAtom(environmentId);
  const create = clients.projects.createNew.permissionAtom(environmentId);
  const move = clients.handoff.start.permissionAtom(environmentId);
  const cancelMove = clients.handoff.cancel.permissionAtom(environmentId);
  const adopt = clients.handoff.adopt.permissionAtom(environmentId);
  const peerAnswer = clients.peers.answerRequest.permissionAtom(environmentId);
  const peerSupport = Atom.map(
    clients.server.configValueAtom(environmentId),
    offersLinkedEnvironments,
  );
  const canImport = clients.agentSessions.agentSessionImport.permissionAtom(environmentId);
  const answerReport = clients.server.answerFeedbackRequest.permissionAtom(environmentId);
  const answer = clients.server.answerSecretRequest.permissionAtom(environmentId);
  const store = clients.server.storePastedSecret.permissionAtom(environmentId);
  const privateInputs = Atom.make((get) => {
    const config = get(clients.server.configValueAtom(environmentId));
    const auth = get(session);
    return {
      answer: get(answer),
      store: config?.pastedSecretFiles === true && get(store),
      sources:
        auth && sessionGrantsScope(auth, AuthProvidersManageScope)
          ? PrivateInput.references(config)
          : [],
    };
  });
  const queries = createOrchestrationEnvironmentAtoms(runtime, {
    shellState: shells.stateValueAtom,
  });
  const families = createThreadFamilyAtoms(runtime, shells.stateAtom);
  const older = createOlderSettledThreadAtoms(runtime, shells.stateAtom);
  const scope = { environmentId, projectIds: null };
  const merged = families.snapshotAtom(environmentId);
  // Streaming advances the shell cursor even when every sidebar row stays the same.
  const snapshot = Atom.make((get): Rows | null => {
    const next = get(merged);
    const previous = Option.getOrNull(get.self<Rows | null>());
    return previous?.threads === next?.threads && previous?.projects === next?.projects
      ? previous
      : next;
  });
  const state = shells.stateValueAtom(environmentId);
  const statusAtom = Atom.map(state, (s) => s.status);
  const errorAtom = Atom.map(state, (s) => Option.getOrNull(s.error)?.message);
  const hiddenTags = clients.server.hiddenThreadTagsAtom(environmentId);
  const scratchRoot = Atom.map(
    clients.server.configValueAtom(environmentId),
    (config) => config?.scratchWorkspaceRoot,
  );
  const archive = queries.archivedShellSnapshot({ environmentId, input: {} });
  const cut = older.olderSettledAtom(environmentId);
  const before = Atom.map(cut, (value) => value?.before ?? null);
  const search = createThreadSearchResultsAtomFamily({
    labelPrefix: "armada",
    getSearchAtom: (environmentId, input) =>
      input.olderSettledBefore === undefined
        ? queries.threadSearch({ environmentId, input })
        : older.searchAtom(environmentId, input),
    olderSettledBefore: () => before,
  });

  const selected = Atom.make<ThreadId | null>(null);
  const removal = Atom.make((get) => {
    const id = get(selected);
    return id !== null &&
      get(state).removedAt.has(id) &&
      !get(snapshot)?.threads.some((thread) => thread.id === id)
      ? id
      : null;
  });
  const pages = Atom.make(0);
  const shelf = Atom.make((get) => get(older.pagesAtom(scope, get(pages))));
  const releasePages = families.mountRows(
    registry,
    environmentId,
    "older",
    Atom.map(shelf, (value) => value.reads),
  );
  yield* Effect.addFinalizer(() => Effect.sync(releasePages));

  const view = Atom.make((get) => {
    const current = get(snapshot);
    const page = get(shelf);
    const status = get(statusAtom);
    const error = get(errorAtom);
    const header = { type: "shell", status, environmentId, error };
    if (!current) return () => ({ ...header, data: null });
    const hidden = hiddenThreadKeys([
      { environmentId, threads: current.threads, hiddenTags: get(hiddenTags) },
    ]);
    const olderSettled = get(cut);
    const scratch = get(scratchRoot);
    const count = !olderSettled
      ? 0
      : unloadedOlderSettledCount({
          olderSettled: () => olderSettled,
          scopes: [scope],
          threads: current.threads.map((source) => ({ environmentId, source })),
        });
    const auth = get(session);
    const flags = {
      older: count,
      paging: page.status,
      removed: get(removal),
      groups: get(groups),
      privateInputs: get(privateInputs),
      peerSupport: get(peerSupport),
      move: get(peerSupport) && get(move),
      relocate: get(workspaceMoves) && get(relocate),
      promote: get(promote),
      create: get(create),
      cancelMove: get(cancelMove),
      adopt: get(adopt),
      peerAnswer: get(peerAnswer),
      answerReport: get(answerReport),
      canImport: get(canImport),
      configure: get(writeSettings),
      writable: get(writeFile),
      terminalAccess: get(clients.terminalAccess),
      authorizing: auth === null,
      operate: auth !== null && sessionGrantsScope(auth, AuthOrchestrationOperateScope),
    };
    return (now: string) => ({
      ...header,
      data: { ...rows(environmentId, current, hidden, now, scratch), ...flags },
    });
  });
  const events = AtomRegistry.toStream(registry, view).pipe(
    Stream.switchMap((render) =>
      Stream.paginate(
        0,
        Effect.fn("Armada.library.wake")(function* (delay: number) {
          if (delay > 0) yield* Effect.sleep(delay);
          const now = yield* DateTime.now;
          const event = render(DateTime.formatIso(now));
          let next = Infinity;
          for (const row of event.data?.threads ?? []) {
            if (row.snoozedUntil !== null && row.snoozedUntil < next) next = row.snoozedUntil;
          }
          // Node clamps timers above 2^31 milliseconds to a single millisecond.
          const wake =
            Number.isFinite(next) &&
            !isIndefiniteSnooze(DateTime.formatIso(DateTime.makeUnsafe(next)))
              ? Option.some(Math.min(2_147_483_647, next - DateTime.toEpochMillis(now)))
              : Option.none<number>();
          return [[event], wake] as const;
        }),
      ),
    ),
  );

  const archives = Atom.make((get) => {
    const result = get(archive);
    const value = AsyncResult.getOrElse(result, () => null);
    if (!value)
      return { data: null, loading: result.waiting, failed: AsyncResult.isFailure(result) };
    const tags = get(hiddenTags);
    const hidden = hiddenThreadKeys([
      {
        environmentId,
        threads:
          tags === null ? value.threads : [...(get(snapshot)?.threads ?? []), ...value.threads],
        hiddenTags: tags,
      },
    ]);
    return {
      data: rows(environmentId, value, hidden),
      loading: result.waiting,
      failed: AsyncResult.isFailure(result),
    };
  });

  const handle = Effect.fn("Armada.library.read")(function* (
    id: number,
    request: (typeof Command.Type)["request"],
  ) {
    switch (request.type) {
      case "copyLink": {
        const url = Links.threadUrl(environmentId, request.threadId);
        return yield* clients.watch(id, Stream.make({ type: "copyLink", id, url }));
      }
      case "inspectLink": {
        const current = registry.get(snapshot);
        const providers = registry.get(clients.server.providersValueAtom(environmentId));
        const link = Links.inspect(
          request.source,
          current ?? { projects: [], threads: [] },
          providers ?? [],
        );
        if (
          link?.kind === "thread" &&
          link.environmentId !== environmentId &&
          registry.get(peerSupport) &&
          !(yield* SubscriptionRef.get(environments.entries)).get(link.environmentId)?.enabled
        ) {
          const peers = clients.peers;
          peers.refreshNamesLacking(registry, environmentId, [link.environmentId]);
          const names = peers.names({ environmentId, input: {} });
          const read = AtomRegistry.getResult(registry, names, { suspendOnWaiting: true }).pipe(
            Effect.map(
              (result) =>
                result.links.find((row) => row.environmentId === link.environmentId)?.label,
            ),
            Effect.orElseSucceed(() => undefined),
            Effect.map((linkedMachine) => ({
              type: "incoming",
              id,
              link: { ...link, linkedMachine },
            })),
          );
          return yield* clients.watch(id, Stream.fromEffect(read));
        }
        return yield* clients.watch(id, Stream.make({ type: "incoming", id, link }));
      }
      case "older": {
        const page = registry.get(shelf);
        const count = registry.get(pages);
        if (page.status === "failed") older.retryPages(registry, scope, count);
        else if (page.status === "ready" && page.frontier !== null) registry.set(pages, count + 1);
        return;
      }
      case "archives":
        registry.refresh(archive);
        return yield* clients.watch(
          id,
          AtomRegistry.toStream(registry, archives).pipe(
            Stream.map((state) => ({ type: "archives", id, ...state })),
          ),
        );
      case "search": {
        const query = request.query.slice(0, THREAD_SEARCH_QUERY_MAX_LENGTH);
        const key = makeThreadSearchKey([environmentId], query);
        const hits = Atom.make((get) => {
          const result = get(search.results(key));
          const current = get(snapshot);
          const titles =
            current?.threads
              .filter((thread) => threadTitleMatchesQuery(thread.title, query))
              .map((thread) => thread.id) ?? [];
          return {
            type: "matches",
            id,
            titles,
            matches: result.matches,
            loading: result.isLoading,
            failed: result.failed,
          };
        });
        return yield* clients.watch(
          id,
          Stream.unwrap(
            Effect.gen(function* () {
              const release = families.mountRows(
                registry,
                environmentId,
                "search:" + key,
                search.rows(key, environmentId),
              );
              yield* Effect.addFinalizer(() => Effect.sync(release));
              return AtomRegistry.toStream(registry, hits);
            }),
          ),
        );
      }
      case "activity": {
        const { input } = request;
        const query = queries.turnItem({ environmentId, input });
        const read = AtomRegistry.getResult(registry, query, { suspendOnWaiting: true }).pipe(
          Effect.map(({ item }) =>
            item && item.id === input.itemId && item.threadId === input.threadId
              ? {
                  type: "activity",
                  id,
                  item: {
                    id: item.id,
                    sourceThreadId: item.threadId,
                    kind: item.type,
                    status: item.status,
                    ...content(item, "inherited"),
                  },
                }
              : { type: "activity", id, error: "This activity is no longer available." },
          ),
          Effect.orElseSucceed(() => ({
            type: "activity",
            id,
            error: "Could not load the activity.",
          })),
        );
        return yield* clients.watch(id, Stream.fromEffect(read));
      }
      case "find": {
        const config = registry.get(clients.server.configValueAtom(environmentId));
        const target = { environmentId, input: request.input };
        const atom =
          config?.threadFindProgressive === true
            ? queries.threadFindProgressive(target)
            : queries.threadFind(target);
        return yield* clients.watch(
          id,
          AtomRegistry.toStreamResult(registry, atom).pipe(
            Stream.map((result) => ({ type: "found", id, ...result })),
            Stream.catch((error) =>
              Stream.make({
                type: "found",
                id,
                error: thrownErrorMessage(error) ?? "Could not search this conversation.",
              }),
            ),
          ),
        );
      }
      case "relations": {
        const ref = { environmentId, threadId: request.threadId };
        const linked = Atom.make((get) => {
          const current = get(snapshot);
          const projection = get(detail.quietThreadAtom(ref))?.projection;
          const past = get(archive);
          const extra = AsyncResult.getOrElse(past, () => null);
          const status = get(detail.statusAtom(ref));
          const error = get(detail.errorAtom(ref))?.message;
          const hidden = get(hiddenTags);
          const threads =
            current && extra ? [...current.threads, ...extra.threads] : (current?.threads ?? []);
          return {
            type: "relations",
            id,
            threadId: ref.threadId,
            rows: projection
              ? Relationships.describe(environmentId, projection, threads, hidden)
              : [],
            loading: (!projection && !error && status !== "deleted") || past.waiting,
            error:
              error ??
              (AsyncResult.isFailure(past) ? "Archived conversations are unavailable." : undefined),
          };
        });
        return yield* clients.watch(id, AtomRegistry.toStream(registry, linked));
      }
      case "preview": {
        const ref = { environmentId, threadId: request.threadId };
        const project = timeline();
        return yield* clients.watch(
          id,
          AtomRegistry.toStream(registry, detail.stateAtom(ref)).pipe(
            Stream.map((state) => ({
              type: "relatedPreview",
              id,
              threadId: ref.threadId,
              status: state.status,
              error: Option.getOrNull(state.error)?.message ?? state.history.error,
              patch: Option.match(state.data, {
                onSome: (data) => project(data, state.history),
                onNone: () => null,
              }),
            })),
          ),
        );
      }
      case "family": {
        const ref = request.threadId;
        return yield* clients.watch(
          id,
          Stream.unwrap(
            Effect.gen(function* () {
              const release = families.mount(registry, environmentId, ref);
              yield* Effect.addFinalizer(() => Effect.sync(release));
              return AtomRegistry.toStream(registry, families.familyAtom(environmentId, ref)).pipe(
                Stream.filter((result) => !result.waiting && !AsyncResult.isInitial(result)),
                Stream.map((result) => ({
                  type: "family",
                  id,
                  threadId: ref,
                  failed: AsyncResult.isFailure(result),
                })),
              );
            }),
          ),
        );
      }
    }
  });
  const select = (threadId: ThreadId | null) => registry.set(selected, threadId);
  // Counts older settled threads this client has not loaded, as the web's new thread flow does.
  const projectHasThreads = (projectId: ProjectId) =>
    Atom.make(
      (get) =>
        get(snapshot)?.threads.some((thread) => thread.projectId === projectId) === true ||
        (get(cut)?.counts.get(projectId) ?? 0) > 0,
    );
  return { events, handle, select, projectHasThreads };
});
