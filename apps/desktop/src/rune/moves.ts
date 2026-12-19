import {
  handoffRequestDisplay,
  type HandoffRequestItem,
} from "@t3tools/client-runtime/handoff-request";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { createEnvironmentCatalogAtoms } from "@t3tools/client-runtime/state/connections";
import { createEnvironmentShellAtoms } from "@t3tools/client-runtime/state/shell";
import {
  threadAwaitsAdoption,
  threadCanMoveNow,
  threadCanStartHandoff,
  threadHandoffClosesComposer,
} from "@t3tools/client-runtime/state/peerLinks";
import type { EnvironmentThreadShell } from "@t3tools/client-runtime/state/models";
import {
  EnvironmentId,
  type OrchestrationV2ProjectedTurnItem,
  ProjectId,
  ThreadId,
  TrimmedNonEmptyString,
  TurnItemId,
} from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";

const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("options"), threadId: ThreadId }),
  Schema.Struct({
    type: Schema.Literal("start"),
    threadId: ThreadId,
    environmentId: EnvironmentId,
    projectId: Schema.optionalKey(ProjectId),
    turnItemId: Schema.optionalKey(TurnItemId),
  }),
  Schema.Struct({ type: Schema.Literal("decline"), threadId: ThreadId, turnItemId: TurnItemId }),
  Schema.Struct({
    type: Schema.Literal("cancel"),
    threadId: ThreadId,
    handoffId: TrimmedNonEmptyString,
  }),
  Schema.Struct({ type: Schema.Literal("adopt"), threadId: ThreadId }),
]);

export const Command = Schema.Struct({ action: Schema.Literal("move"), request: Request });

export function movement(shell: EnvironmentThreadShell) {
  const handoff = shell.handoff;
  return {
    canMove: threadCanMoveNow(shell),
    canStart: threadCanStartHandoff(handoff),
    adopt: threadAwaitsAdoption(shell.source),
    move: handoff
      ? {
          id: handoff.handoffId,
          state: handoff.state,
          label: handoff.label,
          environmentId: handoff.environmentId,
          closed: threadHandoffClosesComposer(handoff),
          threadId: handoff.state === "departed" ? handoff.threadId : undefined,
          error: handoff.state === "failed" ? handoff.lastError : undefined,
        }
      : undefined,
  };
}

export function card(
  item: HandoffRequestItem,
  visibility: OrchestrationV2ProjectedTurnItem["visibility"],
) {
  const display = handoffRequestDisplay(item, visibility);
  return {
    text: item.label ?? "Continue on another machine",
    status: display.kind === "pending" ? "Waiting for your decision" : display.label,
    detail: item.failure ?? item.continuationPrompt,
    handoffRequest:
      display.kind === "pending"
        ? { environmentId: item.environmentId, projectId: item.projectId }
        : undefined,
  };
}

export function make({ runtime, registry, environmentId, handoff }: Clients) {
  const shells = createEnvironmentShellAtoms(runtime);
  const catalog = createEnvironmentCatalogAtoms(runtime);
  const options = (threadId: ThreadId) => {
    const targets = handoff.options({ environmentId, input: { threadId } });
    registry.refresh(targets);
    return AtomRegistry.toStreamResult(registry, targets).pipe(
      Stream.switchMap(({ options, scratch }) => {
        const choices = Atom.make((get) => {
          const entries = get(catalog.catalogValueAtom).entries;
          return options.map((option) => {
            const projects = [...(option.projectChoices ?? [])];
            const saved = entries.get(option.environmentId);
            if (option.projectSelectionRequired && saved?.enabled && !saved.unsupportedReason) {
              const state = get(shells.stateValueAtom(option.environmentId));
              if (Option.isSome(state.snapshot)) {
                for (const project of state.snapshot.value.projects) {
                  if (project.archivedAt === null && !projects.some((p) => p.id === project.id)) {
                    projects.push({
                      id: project.id,
                      title: project.title,
                      workspaceRoot: project.workspaceRoot,
                    });
                  }
                }
              }
            }
            return {
              environmentId: option.environmentId,
              label: saved?.target.label ?? option.label,
              reason: option.reason,
              choose: option.projectSelectionRequired === true,
              projects,
            };
          });
        });
        return AtomRegistry.toStream(registry, choices).pipe(
          Stream.map((rows) => ({ options: rows, scratch: scratch === true })),
        );
      }),
    );
  };
  const perform = Effect.fn("Armada.move.perform")(function* (
    request: Exclude<typeof Request.Type, { type: "options" }>,
  ) {
    const { threadId } = request;
    switch (request.type) {
      case "start": {
        const moved = yield* handoff.start.run(registry, {
          environmentId,
          input: {
            threadId,
            environmentId: request.environmentId,
            projectId: request.projectId,
            turnItemId: request.turnItemId,
          },
        });
        if (moved.state === "failed") return { error: moved.lastError };
        return {};
      }
      case "decline":
        return yield* handoff.cancel.run(registry, {
          environmentId,
          input: { threadId, turnItemId: request.turnItemId },
        });
      case "cancel":
        return yield* handoff.cancel.run(registry, {
          environmentId,
          input: { threadId, handoffId: request.handoffId },
        });
      case "adopt":
        return yield* handoff.adopt.run(registry, { environmentId, input: { threadId } });
    }
  });
  return (id: number, request: typeof Request.Type) => {
    const failure = (cause: unknown) =>
      Stream.make({
        type: "move",
        id,
        error: thrownErrorMessage(cause) ?? "Could not move this conversation.",
      });
    return request.type === "options"
      ? options(request.threadId).pipe(
          Stream.map((data) => ({ type: "move", id, data })),
          Stream.catch(failure),
        )
      : Stream.fromEffect(perform(request)).pipe(
          Stream.map((result) => ({ type: "move", id, ...result })),
          Stream.catch(failure),
        );
  };
}
