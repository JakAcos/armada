import { assert, it } from "@effect/vitest";
import * as Effect from "effect/Effect";
import * as Fiber from "effect/Fiber";
import * as Queue from "effect/Queue";
import * as Schema from "effect/Schema";
import * as TestClock from "effect/testing/TestClock";
import { make } from "./sshPrompts.ts";

const prompt = Schema.decodeUnknownSync(
  Schema.Struct({
    type: Schema.Literal("sshPrompt"),
    destination: Schema.String,
    id: Schema.Number,
  }),
);
const target = (destination: string) => ({
  destination,
  username: null,
  attempt: 1,
  prompt: "Authenticate",
});

it.effect(
  "only sends a response to the matching SSH login after cancellation or interruption",
  () =>
    Effect.gen(function* () {
      const output = yield* Queue.unbounded<object>();
      const { request, answer } = yield* make(output);
      const first = yield* Effect.forkChild(request(target("build")));
      const one = prompt(yield* Queue.take(output));
      const second = yield* Effect.forkChild(request(target("deploy")));
      yield* Fiber.interrupt(first);
      assert.deepStrictEqual(yield* Queue.take(output), { type: "sshPromptClosed", id: one.id });
      const two = prompt(yield* Queue.take(output));
      assert.equal(two.destination, "deploy");
      assert.isFalse(yield* answer(one.id, "stale"));
      assert.isTrue(yield* answer(two.id, " response "));
      assert.equal(yield* Fiber.join(second), " response ");
      assert.deepStrictEqual(yield* Queue.take(output), { type: "sshPromptClosed", id: two.id });
      const cancelled = yield* Effect.forkChild(request(target("build")));
      const three = prompt(yield* Queue.take(output));
      yield* answer(three.id, null);
      assert.isNull(yield* Fiber.join(cancelled));
      assert.isFalse(yield* answer(three.id, "late"));
    }),
);

it.effect("expires unattended SSH prompts and rejects a reply to the old one", () =>
  Effect.gen(function* () {
    const output = yield* Queue.unbounded<object>();
    const { request, answer } = yield* make(output);
    const pending = yield* Effect.forkChild(Effect.flip(request(target("offline"))));
    const { id } = prompt(yield* Queue.take(output));
    yield* TestClock.adjust("3 minutes");
    assert.equal((yield* Fiber.join(pending))._tag, "SshPasswordPromptError");
    assert.deepStrictEqual(yield* Queue.take(output), { type: "sshPromptClosed", id });
    assert.isFalse(yield* answer(id, "late"));
  }),
);
