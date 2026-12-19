import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import * as Operations from "@t3tools/client-runtime/operations";
import {
  groupOnboardingProjects,
  isNewOnboardingProject,
  partitionOnboardingProjects,
  resolveOnboardingProjectId,
} from "@t3tools/client-runtime/project-import";
import { runEnvironmentCommand } from "@t3tools/client-runtime/state/runtime";
import {
  type AgentSessionScanResult,
  CommandId,
  type EnvironmentId,
  ProjectId,
  WS_METHODS,
} from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import * as SecureRandom from "effect/crypto/SecureRandom";
import { AsyncResult, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";

const Import = Schema.Struct({
  type: Schema.Literal("import"),
  scannedAt: Schema.String,
  index: Schema.Int.check(Schema.isGreaterThanOrEqualTo(0)),
  attempt: ProjectId,
});
const Request = Schema.Union([Schema.Struct({ type: Schema.Literal("scan") }), Import]);
export const Command = Schema.Struct({ action: Schema.Literal("imports"), request: Request });

type Workspace = {
  readonly projects: ReadonlyArray<{ readonly id: ProjectId; readonly workspaceRoot: string }>;
};

function roots(environmentId: EnvironmentId, shell: Workspace) {
  return shell.projects.map(({ id, workspaceRoot }) => ({ id, workspaceRoot, environmentId }));
}

function displayPath(path: string, home: string | undefined) {
  if (!home || home.length < 2) return path;
  if (path === home) return "~";
  return path.startsWith(home + "/") || path.startsWith(home + "\\")
    ? "~" + path.slice(home.length)
    : path;
}

export function scanRows(
  result: AgentSessionScanResult,
  environmentId: EnvironmentId,
  shell: Workspace,
  home?: string,
) {
  const fresh = isNewOnboardingProject(roots(environmentId, shell));
  const candidates = result.candidates.map((row, index) => ({ ...row, index }));
  const { recent } = partitionOnboardingProjects(candidates, Date.parse(result.scannedAt));
  const suggested = new Set(recent);
  const { repositories, other } = groupOnboardingProjects(candidates);
  function row(candidate: (typeof candidates)[number], repository: string | null) {
    const known = candidate.alreadyImported || !fresh(environmentId, candidate);
    return {
      index: candidate.index,
      title: candidate.title,
      path: displayPath(candidate.path, home),
      repository,
      count: candidate.threadCount,
      sources: candidate.sources,
      lastActive: candidate.lastActiveAt?.slice(0, 10),
      known,
      suggested: !known && suggested.has(candidate),
    };
  }
  return {
    scannedAt: result.scannedAt,
    truncated: result.truncated === true,
    rows: [
      ...repositories.flatMap((group) =>
        group.candidates.map((candidate) => row(candidate, group.repository)),
      ),
      ...other.map((candidate) => row(candidate, null)),
    ],
  };
}

const rescan = "That scan is out of date. Scan this machine again.";
const offline = "Reconnect to this machine to import projects.";

export function make({ environmentId, registry, agentSessions, shells, server }: Clients) {
  const query = agentSessions.agentSessionScan({ environmentId, input: {} });
  const allowed = agentSessions.agentSessionImport.permissionAtom(environmentId);
  const shell = shells.stateValueAtom(environmentId);
  const workspace = () => {
    const current = registry.get(shell);
    return current.status === "live" ? Option.getOrNull(current.snapshot) : null;
  };
  const run = Effect.fn("Armada.imports.run")(function* (request: typeof Import.Type) {
    const result = registry.get(query);
    const current = workspace();
    if (!current) return { error: offline };
    if (!registry.get(allowed))
      return { error: "This connection cannot import projects or thread history." };
    if (
      !AsyncResult.isSuccess(result) ||
      result.waiting ||
      result.value.scannedAt !== request.scannedAt
    )
      return { error: rescan };
    const candidate = result.value.candidates[request.index];
    if (!candidate) return { error: rescan };
    const existing = resolveOnboardingProjectId(
      roots(environmentId, current),
      environmentId,
      candidate,
    );
    const projectId = existing ?? request.attempt;
    if (existing === null) {
      const random = yield* SecureRandom.SecureRandom;
      yield* runEnvironmentCommand(
        environmentId,
        Operations.createProject({
          projectId,
          commandId: CommandId.make("onboarding:project:create:" + projectId),
          workspaceRoot: candidate.path,
          title: candidate.title,
          createWorkspaceRootIfMissing: false,
          defaultModelSelection: null,
        }).pipe(Effect.provideService(SecureRandom.SecureRandom, random)),
        { method: WS_METHODS.agentSessionsImport },
      );
    }
    const counts = yield* agentSessions.agentSessionImport.run(registry, {
      environmentId,
      input: { projectId, expectedWorkspaceRoot: candidate.path },
    });
    return { result: { ...counts, projectId } };
  });

  return (id: number, request: typeof Request.Type) => {
    if (request.type === "scan") {
      registry.refresh(query);
      return AtomRegistry.toStream(registry, query).pipe(
        Stream.filter((value) => !value.waiting && !AsyncResult.isInitial(value)),
        Stream.map((value) => {
          const current = workspace();
          if (!current) return { type: "imports", id, error: offline };
          if (!AsyncResult.isSuccess(value))
            return { type: "imports", id, error: "Could not scan agent history on this machine." };
          const home = registry.get(server.configValueAtom(environmentId))?.homeDirectory;
          return { type: "imports", id, scan: scanRows(value.value, environmentId, current, home) };
        }),
      );
    }
    return Stream.fromEffect(run(request)).pipe(
      Stream.map((result) => ({ type: "imports", id, ...result })),
      Stream.catch((cause) =>
        Stream.make({
          type: "imports",
          id,
          error: thrownErrorMessage(cause) ?? "Could not import this project.",
        }),
      ),
    );
  };
}
