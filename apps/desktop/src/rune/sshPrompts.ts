import type { SshPasswordRequest } from "@t3tools/ssh/auth";
import { SshPasswordPromptError } from "@t3tools/ssh/errors";
import * as Context from "effect/Context";
import * as Deferred from "effect/Deferred";
import * as Effect from "effect/Effect";
import * as Queue from "effect/Queue";
import * as Semaphore from "effect/Semaphore";

export const make = Effect.fn("Armada.ssh.prompts")(function* (output: Queue.Enqueue<object>) {
  const gate = yield* Semaphore.make(1);
  let serial = 0;
  let current: { id: number; reply: Deferred.Deferred<string | null> } | undefined;
  const request = Effect.fn("Armada.ssh.request")(function* ({
    destination,
    username,
    attempt,
  }: SshPasswordRequest) {
    const reply = yield* Deferred.make<string | null>();
    const id = ++serial;
    return yield* Effect.acquireUseRelease(
      Effect.sync(() => {
        current = { id, reply };
      }),
      () =>
        Queue.offer(output, { type: "sshPrompt", id, destination, username, attempt }).pipe(
          Effect.andThen(Deferred.await(reply)),
          Effect.timeoutOrElse({
            duration: "3 minutes",
            orElse: () =>
              Effect.fail(new SshPasswordPromptError({ message: "SSH authentication timed out." })),
          }),
        ),
      () => {
        current = undefined;
        return Queue.offer(output, { type: "sshPromptClosed", id });
      },
    );
  }, gate.withPermit);
  return {
    request,
    answer: Effect.fn("Armada.ssh.answer")(function* (id: number, value: string | null) {
      if (current?.id !== id) return false;
      return yield* Deferred.succeed(current.reply, value);
    }),
  };
});

export class Prompts extends Context.Service<Prompts, Effect.Success<ReturnType<typeof make>>>()(
  "@t3tools/desktop/rune/sshPrompts/Prompts",
) {}
