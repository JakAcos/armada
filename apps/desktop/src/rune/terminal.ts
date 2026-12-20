import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { runAtomCommand } from "@t3tools/client-runtime/state/runtime";
import {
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
  TrimmedNonEmptyString,
} from "@t3tools/contracts";
import { projectScriptRuntimeEnv } from "@t3tools/shared/projectScripts";
import * as Cause from "effect/Cause";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";
import * as Links from "./terminalLinks.ts";

const encodeTarget = Schema.encodeEffect(Schema.fromJsonString(Schema.Array(Schema.String)));
const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("link"), input: Links.Input }),
  Schema.Struct({
    type: Schema.Literal("attach"),
    input: TerminalAttachInput,
    projectRoot: Schema.optionalKey(TrimmedNonEmptyString),
  }),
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

export function make({
  registry,
  environmentId,
  watch,
  server,
  terminal: atoms,
  terminalAccess,
}: Clients) {
  const access = AtomRegistry.toStream(registry, terminalAccess).pipe(Stream.changes);
  const metadata = access.pipe(
    Stream.switchMap((mode): Stream.Stream<object> => {
      if (mode === "waiting" || mode === "denied")
        return Stream.make({ type: "terminals", terminals: [] });
      return AtomRegistry.toStreamResult(
        registry,
        atoms.metadata({ environmentId, input: null }),
      ).pipe(
        Stream.map((terminals) => ({
          type: "terminals",
          terminals: terminals.map(
            ({ terminalId, threadId, label, status, hasRunningSubprocess }) => ({
              terminalId,
              threadId,
              label,
              status,
              hasRunningSubprocess,
            }),
          ),
        })),
        Stream.catch(() => Stream.make({ type: "error", message: "Could not list terminals." })),
      );
    }),
  );
  const frames = (id: number, input: TerminalAttachInput) => {
    let observed = false;
    return access.pipe(
      Stream.switchMap((mode) => {
        if (mode === "waiting" || mode === "denied") return Stream.empty;
        const project = projectOutput();
        const { threadId, terminalId } = input;
        // A viewer gaining operate permission must not restart a stopped shell.
        const source =
          mode === "read"
            ? atoms.observe({ environmentId, input: { threadId, terminalId } })
            : atoms.attach({
                environmentId,
                input: observed ? { ...input, restartIfNotRunning: false, resume: true } : input,
              });
        observed ||= mode === "read";
        return AtomRegistry.toStreamResult(registry, source).pipe(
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
  };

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
      case "link": {
        const config = registry.get(server.configValueAtom(environmentId));
        const target = Links.resolve(environmentId, id, request.input, config ?? {});
        return yield* watch(id, Stream.fromEffect(target));
      }
      case "attach": {
        const { input, projectRoot } = request;
        // Project actions open terminals with this env; a shell started without it restarts then.
        const env =
          projectRoot === undefined
            ? undefined
            : projectScriptRuntimeEnv({
                project: { cwd: projectRoot },
                worktreePath: input.worktreePath ?? null,
              });
        return yield* watch(id, frames(id, env ? { ...input, env } : input));
      }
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
  return { metadata, handle, write };
}
