import { sourceControlClients } from "@t3tools/client-runtime/source-control-clients";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import {
  buildMenuItems,
  createVcsActionManager,
  createVcsEnvironmentAtoms,
  requiresDefaultBranchConfirmation,
  vcsActionLabelText,
} from "@t3tools/client-runtime/state/vcs";
import {
  GitRunStackedActionInput,
  ReviewBranchCommitsInput,
  ReviewDiffPreviewInput,
  VcsCreateRefInput,
  VcsInitInput,
  VcsListRefsInput,
  VcsPullInput,
  VcsStatusInput,
  type VcsStatusResult,
  VcsSwitchRefInput,
  WS_METHODS,
} from "@t3tools/contracts";
import * as Cause from "effect/Cause";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AtomRegistry } from "effect/reactivity";

import type { Clients } from "./clients.ts";

const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("status"), input: VcsStatusInput }),
  Schema.Struct({ type: Schema.Literal("refresh"), input: VcsStatusInput }),
  Schema.Struct({ type: Schema.Literal("refs"), input: VcsListRefsInput }),
  Schema.Struct({ type: Schema.Literal("create"), input: VcsCreateRefInput }),
  Schema.Struct({ type: Schema.Literal("switch"), input: VcsSwitchRefInput }),
  Schema.Struct({ type: Schema.Literal("init"), input: VcsInitInput }),
  Schema.Struct({ type: Schema.Literal("pull"), input: VcsPullInput }),
  Schema.Struct({ type: Schema.Literal("run"), input: GitRunStackedActionInput }),
  Schema.Struct({ type: Schema.Literal("cancel"), input: VcsStatusInput, actionId: Schema.String }),
  Schema.Struct({ type: Schema.Literal("diff"), input: ReviewDiffPreviewInput }),
  Schema.Struct({ type: Schema.Literal("commits"), input: ReviewBranchCommitsInput }),
]);

export const Command = Schema.Struct({ action: Schema.Literal("review"), request: Request });

export function statusSummary(status: VcsStatusResult, canWrite: boolean) {
  const { workingTree, isDefaultRef } = status;
  const link = status.pr && sourceControlClients.parseChangeRequestUrl(status.pr.url)?.link;
  return {
    isRepo: status.isRepo,
    canWrite,
    refName: status.refName,
    headSha: status.headSha,
    isDefaultRef,
    hasPrimaryRemote: status.hasPrimaryRemote,
    hasUpstream: status.hasUpstream,
    ahead: status.aheadCount,
    behind: status.behindCount,
    pr:
      status.pr && link && link.number === status.pr.number
        ? {
            ...status.pr,
            host: (link.authority ?? link.host).toLowerCase(),
            repository: link.repository,
          }
        : status.pr,
    changes: status.hasWorkingTreeChanges,
    filesDigest: workingTree.filesDigest,
    root: workingTree.rootPath,
    additions: workingTree.insertions,
    deletions: workingTree.deletions,
    base: status.branchChanges?.baseRef,
    actions: buildMenuItems(status, false, status.hasPrimaryRemote)
      .filter((item) => !item.disabled && (canWrite || item.kind === "open_pr"))
      .map(({ label, dialogAction, kind }) => ({
        label,
        action: kind === "open_pr" ? "open" : dialogAction,
        confirmDefault:
          dialogAction !== undefined &&
          requiresDefaultBranchConfirmation(dialogAction, isDefaultRef),
      })),
  };
}

export function make({ runtime, registry, environmentId }: Clients) {
  const vcs = createVcsEnvironmentAtoms(runtime);
  const actions = createVcsActionManager(runtime);
  const perform = Effect.fn("Armada.review.perform")(function* (
    request: Exclude<typeof Request.Type, { type: "status" }>,
  ) {
    switch (request.type) {
      case "refresh":
        yield* vcs.refreshStatus.run(registry, {
          environmentId,
          input: { ...request.input, omitResult: true },
        });
        return {};
      case "refs":
        if (request.input.query !== undefined) yield* Effect.sleep("120 millis");
        return yield* vcs.readRefs.run(registry, { environmentId, input: request.input });
      case "create":
        return yield* vcs.createRef.run(registry, { environmentId, input: request.input });
      case "switch":
        return yield* vcs.switchRef.run(registry, { environmentId, input: request.input });
      case "init":
        yield* vcs.init.run(registry, { environmentId, input: request.input });
        return {};
      case "pull":
        return yield* vcs.pull.run(registry, { environmentId, input: request.input });
      case "run": {
        const {
          cwd,
          actionId,
          action,
          commitMessage,
          featureBranch,
          expectedBranch,
          filePaths,
          threadId,
          projectId,
        } = request.input;
        const result = yield* actions.runStackedAction({ environmentId, cwd }).run(registry, {
          actionId,
          action,
          ...(commitMessage !== undefined ? { commitMessage } : {}),
          ...(featureBranch !== undefined ? { featureBranch } : {}),
          ...(expectedBranch !== undefined ? { expectedBranch } : {}),
          ...(filePaths !== undefined ? { filePaths } : {}),
          ...(threadId !== undefined ? { threadId } : {}),
          ...(projectId !== undefined ? { projectId } : {}),
        });
        return {
          title: result.toast.title,
          description: result.toast.description,
          url: result.pr.url,
        };
      }
      case "cancel": {
        const current = registry.get(actions.stateAtom({ environmentId, cwd: request.input.cwd }));
        if (current.actionId === request.actionId) current.cancel?.();
        return {};
      }
      case "commits":
        return yield* runEnvironmentRpcCommand(
          environmentId,
          WS_METHODS.reviewGetBranchCommits,
          request.input,
        );
      case "diff": {
        const { sources } = yield* runEnvironmentRpcCommand(
          environmentId,
          WS_METHODS.reviewGetDiffPreview,
          request.input,
        );
        return { sources };
      }
    }
  });
  return (id: number, request: typeof Request.Type) => {
    const failure = (cause: unknown) => ({
      type: "review",
      id,
      error: thrownErrorMessage(cause) ?? "Source control request failed.",
    });
    if (request.type === "status") {
      return AtomRegistry.toStreamResult(
        registry,
        vcs.status({
          environmentId,
          input: { cwd: request.input.cwd, includeRemote: true, omitWorkingTreeFiles: true },
        }),
      ).pipe(
        Stream.zipLatest(
          AtomRegistry.toStream(registry, vcs.createRef.permissionAtom(environmentId)),
        ),
        Stream.map(([status, canWrite]) => ({
          type: "review",
          id,
          result: { kind: "status", data: statusSummary(status, canWrite) },
        })),
        Stream.catch((error) => Stream.make(failure(error))),
      );
    }
    const result = Stream.fromEffect(
      perform(request).pipe(
        Effect.matchCause({
          onSuccess: (data) => ({ type: "review", id, result: { kind: request.type, data } }),
          onFailure: (cause) =>
            Cause.hasInterruptsOnly(cause)
              ? { type: "review", id, error: "Cancelled." }
              : failure(Cause.squash(cause)),
        }),
      ),
    );
    if (request.type !== "run") return result;
    const { actionId, cwd } = request.input;
    const progress = AtomRegistry.toStream(
      registry,
      actions.stateAtom({ environmentId, cwd }),
    ).pipe(
      Stream.filter((state) => state.isRunning && state.actionId === actionId),
      Stream.map((state) => ({
        type: "review",
        id,
        result: {
          kind: "progress",
          data: {
            label: vcsActionLabelText(state),
            phase: state.currentPhaseLabel,
            cancel: state.cancel !== undefined,
          },
        },
      })),
    );
    return Stream.merge(result, progress, { haltStrategy: "left" });
  };
}
