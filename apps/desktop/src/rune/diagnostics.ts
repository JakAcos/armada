import { errorDisplayMessage, thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { resolveUsageAccess } from "@t3tools/client-runtime/state/usage-access";
import { ServerProcessSignal } from "@t3tools/contracts";
import {
  formatCpuPercent,
  formatCpuTime,
  formatDiagnosticsDuration,
  formatHistoryWindowLabel,
  formatProcessName,
  formatProcessType,
  formatShortProcessName,
  isStaleProcessSignalMessage,
  RESOURCE_HISTORY_WINDOWS,
  resourceHistoryVisualDepths,
} from "@t3tools/shared/diagnosticsFormat";
import { formatByteSize } from "@t3tools/shared/localeNumber";
import * as Cause from "effect/Cause";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";

const Request = Schema.Union([
  Schema.Struct({
    type: Schema.Literal("observe"),
    windowMs: Schema.Int,
  }),
  Schema.Struct({
    type: Schema.Literal("refresh"),
    section: Schema.Literals(["processes", "traces"]),
  }),
  Schema.Struct({
    type: Schema.Literal("signal"),
    pid: Schema.Int,
    startTimeMs: Schema.Int,
    signal: ServerProcessSignal,
  }),
]);
type Request = typeof Request.Type;
export const Command = Schema.Struct({
  action: Schema.Literal("diagnostics"),
  request: Request,
});

const MAX_PROCESSES = 200;
const MAX_TRACE_ROWS = 10;
const MAX_CAUSE = 400;
const NO_SIGNAL = "This connection cannot signal processes on the selected environment.";

const count = (value: number) => value.toLocaleString("en-US");
const epoch = (value: DateTime.Utc) => DateTime.toEpochMillis(value);
/** A failure's message without its stack frames, which the compact lists have no room for. */
function clip(cause: string) {
  const text = cause.split("\n", 1)[0]!.trim();
  return text.length <= MAX_CAUSE ? text : `${text.slice(0, MAX_CAUSE - 1).trimEnd()}…`;
}

function failureMessage(result: AsyncResult.AsyncResult<unknown, unknown>) {
  if (result._tag !== "Failure") return null;
  const error = Cause.squash(result.cause);
  return (
    (error instanceof Error ? errorDisplayMessage(error) : null) ??
    "The environment request failed."
  );
}

function stat(label: string, value: string, help: string | null = null, tone = "default") {
  return { label, value, help, tone };
}

/** The selected environment's live processes, resource history and trace summary, while the panel is open. */
export function make({ environmentId, registry, server, sessionState }: Clients) {
  const processesQuery = server.processDiagnostics({ environmentId, input: {} });
  const tracesQuery = server.traceDiagnostics({ environmentId, input: {} });
  const canSignal = server.signalProcess.permissionAtom(environmentId);

  const readable = Atom.make((get) => {
    const session = get(sessionState);
    return (
      session !== null &&
      resolveUsageAccess({
        connectionPhase: "connected",
        session,
        hasSessionError: false,
      }).canReadDiagnostics
    );
  });

  const access = Atom.make((get) => {
    const session = get(sessionState);
    if (session === null)
      return { canRead: false, message: "Checking diagnostics access…", signalReason: null };
    const result = resolveUsageAccess({
      connectionPhase: "connected",
      session,
      hasSessionError: false,
    });
    const signal = get(canSignal);
    return {
      canRead: result.canReadDiagnostics,
      message: result.error,
      signalReason: signal ? null : NO_SIGNAL,
    };
  });

  const processes = Atom.make((get) => {
    if (!get(readable)) return null;
    const result = get(processesQuery);
    const data = AsyncResult.getOrElse(result, () => null);
    const errors = [
      data ? Option.getOrNull(data.error)?.message : null,
      failureMessage(result),
    ].filter((message) => message != null);
    const shown = data?.processes.slice(0, MAX_PROCESSES) ?? [];
    return {
      refreshing: result.waiting,
      checkedAt: data ? epoch(data.readAt) : null,
      stats: [
        stat("Child Processes", data ? count(data.processCount) : "..."),
        stat(
          "CPU",
          data ? `${formatCpuPercent(data.totalCpuPercent)}%` : "...",
          "Total CPU across live child processes of the current server process. Armada and other parent processes are not included.",
        ),
        stat(
          "Memory",
          data ? formatByteSize(data.totalRssBytes) : "...",
          "Total resident memory across live child processes of the current server process. Armada and other parent processes are not included.",
        ),
        stat("Server PID", data ? String(data.serverPid) : "..."),
      ],
      errors,
      rows: shown.map((process) => ({
        pid: process.pid,
        startTimeMs: process.startTimeMs,
        name: formatProcessName(process),
        command: process.command,
        kind: formatProcessType(process),
        cpu: `${formatCpuPercent(process.cpuPercent)}%`,
        memory: formatByteSize(process.rssBytes),
        age: process.elapsed,
        depth: Math.min(process.depth, 6),
      })),
      more: (data?.processes.length ?? 0) - shown.length,
      empty:
        result.waiting && data === null
          ? "Loading live processes..."
          : "No live descendant processes found.",
    };
  });

  const history = (window: (typeof RESOURCE_HISTORY_WINDOWS)[number]) =>
    Atom.make((get) => {
      if (!get(readable)) return null;
      const result = get(
        server.processResourceHistory({
          environmentId,
          input: { windowMs: window.windowMs, bucketMs: window.bucketMs },
        }),
      );
      const data = AsyncResult.getOrElse(result, () => null);
      const errors = [
        data ? Option.getOrNull(data.error)?.message : null,
        failureMessage(result),
      ].filter((message) => message != null);
      const depths = data ? resourceHistoryVisualDepths(data.topProcesses) : [];
      return {
        windowMs: window.windowMs,
        windows: RESOURCE_HISTORY_WINDOWS.map((option) => ({
          ms: option.windowMs,
          label: formatHistoryWindowLabel(option.windowMs),
        })),
        checkedAt: data ? epoch(data.readAt) : null,
        stats: [
          stat(
            "CPU Time",
            data ? formatCpuTime(data.totalCpuSecondsApprox) : "...",
            "Approximate active CPU time for the Armada server root process and its descendants during the selected window. It grows only while sampled processes use CPU and older samples leave as the window moves.",
          ),
          stat(
            "Samples",
            data ? count(data.retainedSampleCount) : "...",
            "In-memory process samples retained by the server. The server samples only while diagnostics is open, and this resets when the server restarts.",
          ),
          stat(
            "Interval",
            data
              ? data.sampleIntervalMs === 0
                ? "On demand"
                : formatDiagnosticsDuration(data.sampleIntervalMs)
              : "...",
          ),
          stat("Processes", data ? count(data.topProcesses.length) : "..."),
        ],
        errors,
        bars: (data?.buckets ?? []).map((bucket) => ({
          average: bucket.avgCpuPercent,
          peak: bucket.maxCpuPercent,
          label: `Avg ${formatCpuPercent(bucket.avgCpuPercent)}%, peak ${formatCpuPercent(bucket.maxCpuPercent)}%`,
        })),
        rows: (data?.topProcesses ?? []).slice(0, MAX_PROCESSES).map((process, index) => ({
          key: process.processKey,
          name: formatShortProcessName(process),
          command: process.command,
          root: process.isServerRoot,
          depth: Math.min(depths[index] ?? 0, 6),
          pid: process.pid,
          cpuTime: formatCpuTime(process.cpuSecondsApprox),
          current: `${formatCpuPercent(process.currentCpuPercent)}%`,
          average: `${formatCpuPercent(process.avgCpuPercent)}%`,
          peak: `${formatCpuPercent(process.maxCpuPercent)}%`,
          memory: formatByteSize(process.maxRssBytes),
        })),
        empty:
          result.waiting && data === null
            ? "Collecting process resource samples..."
            : "No process resource samples found for this window.",
      };
    });

  const traces = Atom.make((get) => {
    if (!get(readable)) return null;
    const result = get(tracesQuery);
    const data = AsyncResult.getOrElse(result, () => null);
    const loading = result.waiting && data === null;
    const traceError = data ? Option.getOrNull(data.error) : null;
    const partial = data ? Option.getOrElse(data.partialFailure, () => false) : false;
    return {
      refreshing: result.waiting,
      checkedAt: data ? epoch(data.readAt) : null,
      stats: [
        stat("Spans", data ? count(data.recordCount) : "..."),
        stat(
          "Failures",
          data ? count(data.failureCount) : "...",
          null,
          data && data.failureCount > 0 ? "danger" : "default",
        ),
        stat(
          "Slow Spans",
          data ? count(data.slowSpanCount) : "...",
          data
            ? `Spans with a duration of ${formatDiagnosticsDuration(data.slowSpanThresholdMs)} or longer.`
            : "Spans at or above the configured slow-span threshold.",
          data && data.slowSpanCount > 0 ? "warning" : "default",
        ),
        stat(
          "Parse Errors",
          data ? count(data.parseErrorCount) : "...",
          null,
          data && data.parseErrorCount > 0 ? "warning" : "default",
        ),
      ],
      warning:
        traceError && partial
          ? `Some trace files could not be read, so diagnostics may be incomplete. ${traceError.message}`
          : null,
      errors: [traceError && !partial ? traceError.message : null, failureMessage(result)].filter(
        (message) => message != null,
      ),
      latestFailures: (data?.latestFailures ?? []).slice(0, MAX_TRACE_ROWS).map((failure) => ({
        name: failure.name,
        cause: clip(failure.cause),
        duration: formatDiagnosticsDuration(failure.durationMs),
        at: epoch(failure.endedAt),
      })),
      commonFailures: (data?.commonFailures ?? []).slice(0, MAX_TRACE_ROWS).map((failure) => ({
        name: failure.name,
        cause: clip(failure.cause),
        count: count(failure.count),
        at: epoch(failure.lastSeenAt),
      })),
      slowestSpans: (data?.slowestSpans ?? []).slice(0, MAX_TRACE_ROWS).map((span) => ({
        name: span.name,
        duration: formatDiagnosticsDuration(span.durationMs),
        at: epoch(span.endedAt),
      })),
      empty: {
        latestFailures: loading ? "Loading failures..." : "No failed spans found.",
        commonFailures: loading ? "Loading failure groups..." : "No repeated failures found.",
        slowestSpans: loading ? "Loading slow spans..." : "No spans found.",
      },
    };
  });

  const section = <A>(id: number, key: string, atom: Atom.Atom<A | null>) =>
    AtomRegistry.toStream(registry, atom).pipe(
      Stream.filter((value) => value !== null),
      Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
      Stream.map((value): object => ({ type: "diagnostics", id, [key]: value })),
    );

  const signal = Effect.fn("Armada.diagnostics.signal")(function* (
    request: Extract<Request, { type: "signal" }>,
  ) {
    if (!registry.get(readable) || !registry.get(canSignal)) return { error: NO_SIGNAL };
    const current = AsyncResult.getOrElse(registry.get(processesQuery), () => null);
    const target = current?.processes.find(
      (process) => process.pid === request.pid && process.startTimeMs === request.startTimeMs,
    );
    if (!target) {
      registry.refresh(processesQuery);
      return { error: "This process is no longer listed. Check the list again." };
    }
    const result = yield* server.signalProcess.run(registry, {
      environmentId,
      input: { pid: target.pid, startTimeMs: target.startTimeMs, signal: request.signal },
    });
    registry.refresh(processesQuery);
    if (result.signaled) return { signaled: true };
    const message = Option.getOrUndefined(result.message);
    if (isStaleProcessSignalMessage(message))
      return {
        notice:
          "Process already exited. The process is not a child of the Armada server. It might already have exited.",
      };
    return { error: message ?? `Failed to send ${request.signal}.` };
  });

  return (id: number, request: Request) => {
    if (request.type === "observe") {
      const window =
        RESOURCE_HISTORY_WINDOWS.find((option) => option.windowMs === request.windowMs) ??
        RESOURCE_HISTORY_WINDOWS[1];
      return Stream.mergeAll(
        [
          section(id, "access", access),
          section(id, "processes", processes),
          section(id, "history", history(window)),
          section(id, "traces", traces),
        ],
        { concurrency: "unbounded" },
      );
    }
    if (request.type === "refresh") {
      if (registry.get(readable)) {
        if (request.section === "processes") registry.refresh(processesQuery);
        else registry.refresh(tracesQuery);
      }
      return Stream.empty;
    }
    return Stream.fromEffect(
      signal(request).pipe(
        Effect.catch((cause) =>
          Effect.succeed({
            error: thrownErrorMessage(cause) ?? `Failed to send ${request.signal}.`,
          }),
        ),
        Effect.map((result) => ({ type: "diagnostics", id, ...result })),
      ),
    );
  };
}
