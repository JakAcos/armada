import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { createIssueEnvironmentAtoms } from "@t3tools/client-runtime/state/issues";
import {
  createPullRequestEnvironmentAtoms,
  createPullRequestStackAtomFamily,
} from "@t3tools/client-runtime/state/pull-requests";
import {
  IssueCommentsPageInput,
  IssueListInput,
  IssueRef,
  PullRequestDiffInput,
  PullRequestListInput,
  PullRequestRef,
  PullRequestThreadCommentsInput,
  ThreadIssueKey,
  TrimmedNonEmptyString,
} from "@t3tools/contracts";
import * as Cause from "effect/Cause";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { type AsyncResult, type Atom, AtomRegistry } from "effect/reactivity";

import type { Clients } from "./clients.ts";
import * as View from "./forgeRows.ts";

const queries = Schema.Union([
  Schema.Struct({ type: Schema.Literal("pulls"), input: PullRequestListInput }),
  Schema.Struct({ type: Schema.Literal("issues"), input: IssueListInput }),
  Schema.Struct({ type: Schema.Literal("pull"), input: PullRequestRef }),
  Schema.Struct({ type: Schema.Literal("issue"), input: IssueRef }),
  Schema.Struct({ type: Schema.Literal("checks"), input: PullRequestRef }),
  Schema.Struct({ type: Schema.Literal("activity"), input: PullRequestRef }),
  Schema.Struct({ type: Schema.Literal("stack"), input: PullRequestRef }),
  Schema.Struct({ type: Schema.Literal("pullLinks"), input: PullRequestRef }),
  Schema.Struct({ type: Schema.Literal("issueLinks"), input: ThreadIssueKey }),
  Schema.Struct({
    type: Schema.Literal("diff"),
    input: PullRequestDiffInput,
    headSha: Schema.optional(TrimmedNonEmptyString),
  }),
  Schema.Struct({ type: Schema.Literal("olderComments"), input: IssueCommentsPageInput }),
  Schema.Struct({ type: Schema.Literal("replies"), input: PullRequestThreadCommentsInput }),
]);

export const Command = Schema.Struct({
  action: Schema.Literal("forge"),
  request: queries,
  refresh: Schema.optional(Schema.Boolean),
});

export function make({ runtime, registry, environmentId }: Clients) {
  const pulls = createPullRequestEnvironmentAtoms(runtime);
  const stacks = createPullRequestStackAtomFamily(runtime, pulls.refreshes);
  const issues = createIssueEnvironmentAtoms(runtime);
  const target = <Input>(input: Input) => ({ environmentId, input });
  const read = <A, E>(query: Atom.Atom<AsyncResult.AsyncResult<A, E>>, refresh = false) => {
    if (refresh) registry.refresh(query);
    return AtomRegistry.getResult(registry, query, { suspendOnWaiting: true });
  };
  const perform = Effect.fn("Armada.forge.read")(function* ({
    request,
    refresh = false,
  }: typeof Command.Type) {
    switch (request.type) {
      case "pulls": {
        if (refresh) yield* pulls.invalidate.run(registry, target({}));
        const page = yield* read(pulls.list(target(request.input)), refresh);
        return View.pulls(page);
      }
      case "issues": {
        const page = target(request.input);
        if (request.input.cursors !== undefined)
          return View.issues(yield* issues.listPage.run(registry, page));
        if (refresh) issues.refreshList(registry, page, "manual");
        return View.issues(yield* read(issues.list(page)));
      }
      case "pull": {
        if (refresh) yield* pulls.invalidate.run(registry, target({ reference: request.input }));
        const detail = yield* read(pulls.detail(target(request.input)), refresh);
        return View.pullDetail(detail);
      }
      case "issue": {
        const query = issues.detail(target(request.input));
        if (refresh) issues.oweDetailRefresh(registry, query);
        return View.issueDetail(yield* read(query, refresh));
      }
      case "checks": {
        const result = yield* read(pulls.checks(target(request.input)), refresh);
        return result ?? { checks: [] };
      }
      case "activity":
        return View.activity(yield* read(pulls.activity(target(request.input)), refresh));
      case "stack":
        return { stack: yield* read(stacks(target(request.input)), refresh) };
      case "issueLinks":
        return yield* read(issues.linkedThreads(target(request.input)), refresh);
      case "pullLinks":
        return yield* read(pulls.linkedThreads(target(request.input)), refresh);
      case "diff":
        return yield* read(
          pulls.diff(
            target({
              ...request.input,
              ...(request.headSha ? { cacheHeadSha: request.headSha } : {}),
            }),
          ),
          refresh,
        );
      case "olderComments":
        return yield* issues.comments.run(registry, target(request.input));
      case "replies":
        return yield* pulls.threadComments.run(registry, target(request.input));
    }
  });
  return (id: number, command: typeof Command.Type) =>
    Stream.fromEffect(perform(command)).pipe(
      Stream.map((data) => ({ type: "forge", id, result: { kind: command.request.type, data } })),
      Stream.catchCause((cause) =>
        Cause.hasInterruptsOnly(cause)
          ? Stream.empty
          : Stream.make({
              type: "forge",
              id,
              error: thrownErrorMessage(Cause.squash(cause)) ?? "Could not read this repository.",
            }),
      ),
    );
}
