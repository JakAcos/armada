import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { runAtomCommand } from "@t3tools/client-runtime/state/runtime";
import {
  createTerminalEnvironmentAtoms,
  INITIAL_TERMINAL_OUTPUT_CURSOR,
  readTerminalOutputUpdate,
  type TerminalBufferState,
} from "@t3tools/client-runtime/state/terminal";
import { terminalInputWriter } from "@t3tools/client-runtime/terminal-input-writer";
import {
  TerminalAttachInput,
  TerminalClearInput,
  TerminalResizeInput,
  type TerminalWriteInput,
} from "@t3tools/contracts";
import * as Cause from "effect/Cause";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import * as SubscriptionRef from "effect/SubscriptionRef";
import { AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";

const encodeTarget = Schema.encodeEffect(Schema.fromJsonString(Schema.Array(Schema.String)));
const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("attach"), input: Schema.NullOr(TerminalAttachInput) }),
  Schema.Struct({ type: Schema.Literal("resize"), input: TerminalResizeInput }),
  Schema.Struct({ type: Schema.Literals(["clear", "close"]), input: TerminalClearInput }),
  Schema.Struct({
    type: Schema.Literal("write"),
    input: Schema.Struct({
      ...TerminalClearInput.fields,
      data: Schema.String.check(Schema.isNonEmpty()),
      expectedPid: Schema.optionalKey(Schema.Int.check(Schema.isGreaterThan(0))),
      reply: Schema.optionalKey(Schema.Boolean),
    }),
  }),
]);

export const Command = Schema.Struct({ action: Schema.Literal("terminal"), request: Request });

export function projectOutput() {
  let cursor = INITIAL_TERMINAL_OUTPUT_CURSOR;
  return (state: TerminalBufferState) => {
    const update = readTerminalOutputUpdate(state.output, cursor);
    cursor = update.cursor;
    return {
      status: state.status,
      error: state.error,
      pid: state.supportsConditionalWrites ? state.pid : null,
      grid: state.grid,
      reset: update.type === "reset",
      data: update.type === "none" ? "" : update.data,
    };
  };
}

interface Watch {
  readonly id: number;
  readonly input: TerminalAttachInput;
}

export const make = Effect.fn("Armada.terminal")(function* ({
  runtime,
  registry,
  environmentId,
}: Clients) {
  const atoms = createTerminalEnvironmentAtoms(runtime);
  const watch = yield* SubscriptionRef.make<Watch | null>(null);
  const metadata = AtomRegistry.toStreamResult(
    registry,
    atoms.metadata({ environmentId, input: null }),
  ).pipe(
    Stream.map((terminals) => ({
      type: "terminals",
      terminals: terminals.map(({ terminalId, threadId, label, status, hasRunningSubprocess }) => ({
        terminalId,
        threadId,
        label,
        status,
        hasRunningSubprocess,
      })),
    })),
    Stream.catch(() => Stream.make({ type: "error", message: "Could not list terminals." })),
  );
  const frames = SubscriptionRef.changes(watch).pipe(
    Stream.switchMap((target) => {
      if (!target) return Stream.empty;
      const { id, input } = target;
      const project = projectOutput();
      return AtomRegistry.toStreamResult(registry, atoms.attach({ environmentId, input })).pipe(
        Stream.filter((state) => state.version > 0),
        Stream.map((state) => ({ type: "terminal", id, ...project(state) })),
        Stream.catch((cause) =>
          Stream.make({
            type: "terminal",
            id,
            status: "error",
            error: thrownErrorMessage(cause) ?? "Could not open the terminal.",
          }),
        ),
      );
    }),
  );

  const write = Effect.fn("Armada.terminal.write")(function* (
    input: Pick<TerminalWriteInput, "terminalId" | "threadId" | "expectedPid" | "data" | "reply">,
  ) {
    const key = yield* encodeTarget([environmentId, input.threadId, input.terminalId]);
    let error: unknown;
    yield* Effect.promise((signal) =>
      terminalInputWriter(key)(input.data, async (data, framing, cancelled) => {
        const result = await runAtomCommand(
          registry,
          atoms.write,
          {
            environmentId,
            input: { ...input, data, ...framing },
          },
          { signal, reportFailure: false },
        );
        if (result._tag === "Success") return true;
        if (!cancelled?.()) error = Cause.squash(result.cause);
        return false;
      }),
    );
    if (error !== undefined) return yield* Effect.fail(error);
  });
  const handle = Effect.fn("Armada.terminal.handle")(function* (
    id: number,
    request: typeof Request.Type,
  ) {
    switch (request.type) {
      case "attach":
        return yield* SubscriptionRef.set(
          watch,
          request.input ? { id, input: request.input } : null,
        );
      case "resize":
        return yield* atoms.resize.run(registry, { environmentId, input: request.input });
      case "clear":
        return yield* atoms.clear.run(registry, { environmentId, input: request.input });
      case "close":
        return yield* atoms.close.run(registry, { environmentId, input: request.input });
      case "write":
        return yield* write(request.input);
    }
  });
  return { metadata, frames, handle };
});
