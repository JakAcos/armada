import { assert, it } from "@effect/vitest";
import * as Effect from "effect/Effect";
import * as Queue from "effect/Queue";
import { serve } from "./windows.ts";

it.effect("isolates matching request IDs and drops late requests after a window closes", () =>
  Effect.gen(function* () {
    const input = yield* Queue.unbounded<string>();
    const output = yield* Queue.unbounded<object>();
    yield* serve(input, output, null, (commands, events, environmentId) =>
      Queue.take(commands).pipe(
        Effect.flatMap(({ id, command }) => Queue.offer(events, { id, command, environmentId })),
        Effect.forever,
      ),
    ).pipe(Effect.forkScoped);

    const command = { action: "select", threadId: "same-thread-id" };
    const child = { windowId: 7 };
    const request = { id: 1, command };
    yield* Queue.offer(
      input,
      JSON.stringify({ ...child, windowAction: "open", environmentId: "remote" }),
    );
    yield* Queue.offer(input, JSON.stringify({ ...child, ...request }));
    assert.deepStrictEqual(yield* Queue.take(output), {
      ...child,
      type: "window",
      event: { ...request, environmentId: "remote" },
    });
    yield* Queue.offer(input, JSON.stringify({ ...child, id: 1, command: { action: "invalid" } }));
    assert.deepStrictEqual(yield* Queue.take(output), {
      ...child,
      type: "window",
      event: { type: "result", id: 1, error: "The desktop request was invalid." },
    });
    yield* Queue.offer(input, JSON.stringify({ ...child, windowAction: "close" }));
    yield* Queue.offer(
      input,
      JSON.stringify({
        ...child,
        id: 2,
        command: { action: "deleteThread", threadId: "same-thread-id" },
      }),
    );
    yield* Queue.offer(input, JSON.stringify(request));
    assert.deepStrictEqual(yield* Queue.take(output), { ...request, environmentId: null });
  }),
);
