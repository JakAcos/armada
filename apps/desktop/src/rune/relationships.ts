import { threadKey } from "@t3tools/client-runtime/state/entities";
import type { ThreadStructure } from "@t3tools/client-runtime/state/models";
import {
  deriveThreadRelationshipGraph,
  immediateThreadRelationships,
  isParentThreadRelationship,
  orderWebThreadLineageRows,
  resolveMergeBackTargetThreadId,
  selectLatestSubagentsByChildThread,
  threadRelationshipRowStatus,
} from "@t3tools/client-runtime/state/thread-relationships";
import { hiddenThreadKeys } from "@t3tools/client-runtime/state/threads";
import { resolveLatestMergeBackRun } from "@t3tools/client-runtime/state/thread-workflows";
import {
  type EnvironmentId,
  type OrchestrationV2ThreadShell,
  type OrchestrationV2Subagent,
  isOrchestrationV2WorkActive,
} from "@t3tools/contracts";

function canStop(agent: OrchestrationV2Subagent, status: string | null) {
  return (
    agent.startedAt !== null &&
    isOrchestrationV2WorkActive(agent.status) &&
    status !== null &&
    ["pending", "running", "waiting"].includes(status) &&
    (agent.origin === "app_owned" ||
      (agent.driver === "claudeAgent" &&
        agent.runId !== null &&
        agent.nativeTaskRef?.strength === "strong" &&
        agent.nativeTaskRef.nativeId !== null))
  );
}

export function describe(
  environmentId: EnvironmentId,
  projection: ThreadStructure,
  threads: ReadonlyArray<OrchestrationV2ThreadShell>,
  hiddenTags: ReadonlyArray<string> | null,
) {
  const graph = deriveThreadRelationshipGraph({ threads, projection });
  const currentThreadId = projection.thread.id;
  const mergeTargetThreadId = resolveMergeBackTargetThreadId(projection);
  const run = mergeTargetThreadId ? resolveLatestMergeBackRun(projection) : null;
  const hidden = hiddenThreadKeys([{ environmentId, threads, hiddenTags }]);
  const agents = selectLatestSubagentsByChildThread(projection.subagents);
  const rows = orderWebThreadLineageRows({
    graph,
    rows: immediateThreadRelationships(graph, currentThreadId),
    currentThreadId,
    mergeTargetThreadId,
  });
  return rows.flatMap((row) => {
    const { threadId, edge } = row;
    const thread = graph.nodes.get(threadId)?.thread;
    if (hidden.has(threadKey({ environmentId, threadId }))) return [];
    const parent = isParentThreadRelationship(edge, currentThreadId);
    if (hiddenTags !== null && !thread && (edge.kind !== "subagent" || parent)) return [];
    const agent = !parent && edge.kind === "subagent" ? agents.get(threadId) : undefined;
    const status = threadRelationshipRowStatus(graph, row);
    const archived = thread?.archivedAt != null;
    const source = threadId === mergeTargetThreadId;
    return [
      {
        threadId,
        projectId: thread?.projectId,
        title:
          thread?.title ||
          agent?.title ||
          (parent ? "Parent conversation" : "Related conversation"),
        kind: parent ? "parent" : thread?.lineage.sideChat ? "sideChat" : edge.kind,
        status,
        archived,
        model: agent?.executedModel ?? agent?.model ?? thread?.modelSelection.model,
        stop: agent && canStop(agent, status) ? agent.id : undefined,
        source,
        mergeRun: source && thread && !archived && thread.activeRunId == null ? run?.id : undefined,
      },
    ];
  });
}
