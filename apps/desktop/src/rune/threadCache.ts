import {
  Persistence,
  decodeStoredThreadSnapshot,
  makeStoredThreadSnapshotEncoder,
  makeThreadCacheWriteOrder,
  storedThreadIsOlderThan,
} from "@t3tools/client-runtime/platform";
import type {
  EnvironmentId,
  OrchestrationV2ThreadDetailSnapshot,
  ThreadId,
} from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";

type Cache = Pick<
  Persistence.EnvironmentCacheStore["Service"],
  "loadThread" | "saveThread" | "saveThreadIfNewer" | "removeThread" | "clear"
>;

// The shared encoder limits each page to 4 MiB and yields between batches of rows.
const MAX_PAGES = 8;

export function makeThreadCache(): Cache {
  const encode = makeStoredThreadSnapshotEncoder({ format: "compact" });
  const order = makeThreadCacheWriteOrder();
  const environments = new Map<EnvironmentId, Map<ThreadId, string>>();
  const write = Effect.fn("Armada.threadCache.write")(function* (
    environmentId: EnvironmentId,
    snapshot: OrchestrationV2ThreadDetailSnapshot,
    current: () => boolean,
    idle: boolean,
  ) {
    if (!current()) return false;
    const threadId = snapshot.projection.thread.id;
    const encoded = yield* encode({ environmentId, threadId, snapshot }).pipe(
      Effect.orElseSucceed(() => Option.none()),
    );
    if (!current()) return false;
    const pages = environments.get(environmentId) ?? new Map<ThreadId, string>();
    if (Option.isNone(encoded)) {
      if (!idle) pages.delete(threadId);
      return false;
    }
    if (idle && !storedThreadIsOlderThan(pages.get(threadId), snapshot.snapshotSequence))
      return false;
    pages.delete(threadId);
    pages.set(threadId, encoded.value);
    if (pages.size > MAX_PAGES) {
      const oldest = pages.keys().next();
      if (!oldest.done) pages.delete(oldest.value);
    }
    environments.set(environmentId, pages);
    return true;
  });
  return {
    loadThread: Effect.fn("Armada.threadCache.loadThread")(function* (environmentId, threadId) {
      const page = environments.get(environmentId)?.get(threadId);
      if (page === undefined) return Option.none();
      return yield* decodeStoredThreadSnapshot(page).pipe(
        Effect.map((stored) => stored.snapshot),
        Effect.option,
      );
    }),
    saveThread: Effect.fn("Armada.threadCache.saveThread")((id, snapshot) =>
      order
        .save(id, snapshot.projection.thread.id, (current) => write(id, snapshot, current, false))
        .pipe(Effect.asVoid),
    ),
    saveThreadIfNewer: Effect.fn("Armada.threadCache.saveThreadIfNewer")((id, snapshot, wanted) =>
      write(id, snapshot, wanted, true),
    ),
    removeThread: Effect.fn("Armada.threadCache.removeThread")((id, threadId) =>
      Effect.sync(() => {
        order.removeThread(id, threadId);
        environments.get(id)?.delete(threadId);
      }),
    ),
    clear: Effect.fn("Armada.threadCache.clear")((id) =>
      Effect.sync(() => {
        order.clearEnvironment(id);
        environments.delete(id);
      }),
    ),
  };
}
