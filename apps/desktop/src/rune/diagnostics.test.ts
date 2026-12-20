import { assert, it } from "@effect/vitest";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Stream from "effect/Stream";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import { initializeGT } from "gt-i18n";
import * as Diagnostics from "./diagnostics.ts";

await initializeGT({ defaultLocale: "en" });

const process = { pid: 200, startTimeMs: 5, ppid: 100, pgid: Option.none(), status: "S" };
const listed = {
  serverPid: 100,
  readAt: DateTime.makeUnsafe(0),
  processCount: 1,
  totalRssBytes: 1,
  totalCpuPercent: 0,
  processes: [
    { ...process, cpuPercent: 0, rssBytes: 1, elapsed: "0:01", command: "rg", depth: 0 },
  ].map((entry) => ({ ...entry, childPids: [] })),
  error: Option.none(),
};

function bridge(scopes: ReadonlyArray<string>) {
  const sent: unknown[] = [];
  const processes = Atom.make(AsyncResult.success(listed));
  const server = {
    processDiagnostics: () => processes,
    traceDiagnostics: () => Atom.make(AsyncResult.initial()),
    signalProcess: {
      permissionAtom: () => Atom.make(scopes.includes("environment:maintain")),
      run: (_: unknown, target: { input: { pid: number } }) => {
        sent.push(target.input);
        return Effect.succeed({ ...target.input, signaled: true, message: Option.none() });
      },
    },
  };
  const registry = AtomRegistry.make();
  registry.mount(processes);
  const handle = Diagnostics.make({
    environmentId: "env",
    registry,
    server,
    sessionState: Atom.make({ authenticated: true, scopes }),
  } as never);
  const signal = (startTimeMs: number) =>
    Stream.runCollect(
      handle(1, { type: "signal", pid: 200, startTimeMs, signal: "SIGKILL" }) as Stream.Stream<{
        readonly [key: string]: unknown;
      }>,
    );
  return { sent, signal };
}

// A signal sent past these checks stops a process the user did not pick, or one they may not stop.
it.effect("signals only a listed process identity, and only with the maintain scope", () =>
  Effect.gen(function* () {
    const readOnly = bridge(["diagnostics:read"]);
    assert.match(String((yield* readOnly.signal(5))[0]?.error), /cannot signal/);
    assert.lengthOf(readOnly.sent, 0);

    const maintainer = bridge(["diagnostics:read", "environment:maintain"]);
    assert.isString((yield* maintainer.signal(6))[0]?.error);
    assert.lengthOf(maintainer.sent, 0);
    assert.deepStrictEqual(yield* maintainer.signal(5), [
      { type: "diagnostics", id: 1, signaled: true },
    ]);
    assert.deepStrictEqual(maintainer.sent, [{ pid: 200, startTimeMs: 5, signal: "SIGKILL" }]);
  }),
);
