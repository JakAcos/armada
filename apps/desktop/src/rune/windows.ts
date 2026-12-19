import { EnvironmentId, ThreadId } from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as FiberMap from "effect/FiberMap";
import * as Option from "effect/Option";
import * as Queue from "effect/Queue";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import * as Commands from "./commands.ts";
import * as Cause from "effect/Cause";

const activation = Schema.decodeUnknownOption(
  Schema.fromJsonString(
    Schema.Struct({
      activationId: Schema.Int,
      threadId: Schema.NullOr(ThreadId),
      windowId: Schema.optionalKey(Schema.Never),
    }),
  ),
);

const folders = Schema.decodeUnknownOption(
  Schema.fromJsonString(
    Schema.Struct({
      openFolders: Schema.Array(Schema.NonEmptyString.check(Schema.isMaxLength(65536))).check(
        Schema.isMaxLength(16),
      ),
      windowId: Schema.optionalKey(Schema.Never),
    }),
  ),
);

const control = Schema.decodeUnknownOption(
  Schema.fromJsonString(
    Schema.Struct({
      windowId: Schema.Int,
      windowAction: Schema.Literals(["open", "close"]),
      environmentId: Schema.optionalKey(EnvironmentId),
    }),
  ),
);

function frame(windowId: number, event: object) {
  return { type: "window", windowId, event };
}

export const serve = Effect.fn("Armada.windows")(function* <E, R>(
  input: Queue.Dequeue<string>,
  output: Queue.Enqueue<object>,
  resume: EnvironmentId | null | undefined,
  session: (
    commands: Queue.Dequeue<Commands.Request>,
    events: Queue.Enqueue<object>,
    environmentId: EnvironmentId | null | undefined,
    popout: boolean,
  ) => Effect.Effect<never, E, R>,
  launcher?: {
    readonly acknowledge: (activationId: number, threadId: ThreadId | null) => void;
    readonly openFolders: (paths: ReadonlyArray<string>) => void;
  },
) {
  const main = yield* Queue.bounded<Commands.Request>(64);
  const windows = new Map<number, Queue.Queue<Commands.Request>>();
  const readers = yield* FiberMap.make<number, void, never>();
  const open = Effect.fn("Armada.windows.open")(function* (
    id: number,
    environmentId: EnvironmentId | undefined,
  ) {
    if (windows.has(id)) return;
    const commands = yield* Queue.bounded<Commands.Request>(64);
    const events = yield* Queue.bounded<object>(64);
    windows.set(id, commands);
    yield* Effect.raceFirst(
      session(commands, events, environmentId, true),
      Stream.fromQueue(events).pipe(
        Stream.runForEach((event) => Queue.offer(output, frame(id, event))),
      ),
    ).pipe(
      Effect.scoped,
      Effect.catchCause((cause) =>
        Cause.hasInterruptsOnly(cause)
          ? Effect.void
          : Queue.offer(
              output,
              frame(id, { type: "fatal", message: "The thread window disconnected." }),
            ),
      ),
      Effect.ensuring(Effect.sync(() => windows.delete(id))),
      Effect.ensuring(Queue.shutdown(commands)),
      Effect.asVoid,
      FiberMap.run(readers, id),
    );
  });
  const route = Effect.fn("Armada.windows.route")(function* (line: string) {
    const request = Commands.decode(line);
    if (Option.isSome(request)) {
      const { windowId } = request.value;
      // A queued frame can outlive its window. It must never reach another window's command IDs.
      const mailbox = windowId === undefined ? main : windows.get(windowId);
      if (mailbox) yield* Queue.offer(mailbox, request.value);
      return;
    }
    if (launcher) {
      const reply = activation(line);
      if (Option.isSome(reply)) {
        launcher.acknowledge(reply.value.activationId, reply.value.threadId);
        return;
      }
      const request = folders(line);
      if (Option.isSome(request)) {
        launcher.openFolders(request.value.openFolders);
        return;
      }
    }
    const action = control(line);
    if (Option.isSome(action)) {
      const { windowId, windowAction, environmentId } = action.value;
      if (windowAction === "close") yield* FiberMap.remove(readers, windowId);
      else yield* open(windowId, environmentId);
      return;
    }
    const meta = Commands.decodeId(line);
    const error = "The desktop request was invalid.";
    if (Option.isNone(meta)) return yield* Queue.offer(output, { type: "error", message: error });
    const { id, windowId } = meta.value;
    const event = { type: "result", id, error };
    yield* Queue.offer(output, windowId === undefined ? event : frame(windowId, event));
  });
  return yield* Effect.raceFirst(
    session(main, output, resume, false),
    Queue.take(input).pipe(Effect.flatMap(route), Effect.forever),
  );
});
