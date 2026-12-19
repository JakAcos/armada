import type { EnvironmentThreadShell } from "@t3tools/client-runtime/state/models";
import {
  createThreadNotificationGate,
  isSnoozedForNotification,
  observeThreadNotification,
  threadNotificationTag,
} from "@t3tools/client-runtime/state/thread-notifications";
import type { ThreadId } from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Queue from "effect/Queue";
import * as Stream from "effect/Stream";

type Observation = ReturnType<typeof observeThreadNotification> & {
  readonly thread: EnvironmentThreadShell;
};

export const makeNotifications = Effect.fn("Armada.notifications")(function* () {
  const events = yield* Queue.unbounded<object>();
  let current = new Map<ThreadId, Observation>();
  let paused = false;
  const gate = createThreadNotificationGate<ThreadId>((threadId, kind) => {
    const state = current.get(threadId);
    if (!state) return;
    Queue.offerUnsafe(events, {
      type: "notification",
      threadId,
      kind,
      status: state.status,
      tag: threadNotificationTag(state.thread.environmentId, threadId),
      title: state.thread.title,
    });
  });
  yield* Effect.addFinalizer(() => Effect.sync(gate.clear));
  const pause = Effect.sync(() => {
    paused = true;
    gate.pause();
  });
  const observe = (listed: ReadonlyArray<EnvironmentThreadShell>, now: number) => {
    const prior = current;
    current = new Map();
    for (const thread of listed) {
      const previous = prior.get(thread.id);
      if (!paused && previous?.thread === thread) {
        current.set(thread.id, previous);
        continue;
      }
      const next = { thread, ...observeThreadNotification(thread) };
      current.set(thread.id, next);
      gate.observe(thread.id, previous, next, {
        archived: thread.archivedAt !== null,
        quiet:
          thread.source.latestRunStopRequested === true || thread.source.latestRunQuiet === true,
        snoozed: isSnoozedForNotification(thread, next.completedAt, now),
      });
    }
    paused = false;
    gate.retain(new Set(current.keys()));
  };
  return { events: Stream.fromQueue(events), pause, observe };
});
