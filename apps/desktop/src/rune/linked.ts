import { ConnectionOnboarding } from "@t3tools/client-runtime/connection";
import {
  connectLinkedEnvironment,
  isLinkedThreadWorking,
  linkedThreadFailure,
} from "@t3tools/client-runtime/linked-thread";
import { PeerLinkThreadInput, TurnItemId } from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";
import { address } from "./peerDestinations.ts";
import { content, projectItems } from "./timeline.ts";

const Request = Schema.Union([
  Schema.Struct({
    type: Schema.Literals(["observe", "history", "pair"]),
    target: PeerLinkThreadInput,
  }),
  Schema.Struct({
    type: Schema.Literal("detail"),
    target: PeerLinkThreadInput,
    itemId: TurnItemId,
  }),
]);
export const Command = Schema.Struct({ action: Schema.Literal("linked"), request: Request });

const observe = (
  { peers, registry, environmentId }: Clients,
  id: number,
  input: PeerLinkThreadInput,
  popout: boolean,
) => {
  const args = { environmentId, input };
  const live = peers.threadView(args);
  const last = peers.lastThreadView(args);
  const names = peers.names({ environmentId, input: {} });
  const permission = peers.pairClient.permissionAtom(environmentId);
  peers.refreshNamesLacking(registry, environmentId, [input.environmentId]);
  const atom = Atom.make((get) => {
    const response = get(live);
    const current = AsyncResult.getOrElse(response, () => null);
    const view = current?.thread.projection ? current : get(last);
    const target = AsyncResult.getOrElse(get(names), () => null)?.links.find(
      (row) => row.environmentId === input.environmentId,
    );
    const machine = target?.label ?? input.environmentId;
    const problem = current?.error
      ? linkedThreadFailure(current.error, { via: "the current machine", label: machine })
      : undefined;
    const error = problem
      ? problem.title + ". " + problem.detail
      : AsyncResult.isFailure(response)
        ? "Could not reach this linked conversation."
        : undefined;
    return {
      projection: view?.thread.projection,
      machine,
      mayPair: !popout && !!target && !!current?.thread.projection && !error && get(permission),
      // A stream keeps waiting for its next update even while its snapshot is live.
      live: !!current?.thread.projection && !error,
      error,
      historyBusy: !!current?.history.loading,
      historyFailed: !!current?.history.failed,
      hasMore: !!current?.thread.historyCursor,
    };
  });
  const items = projectItems();
  return AtomRegistry.toStream(registry, atom).pipe(
    Stream.map(({ projection, ...state }) => ({
      type: "linked",
      id,
      ...state,
      title: projection?.thread.title,
      working: !!projection && isLinkedThreadWorking(projection),
      patch: projection ? { ...items(projection), approvals: [], userInputs: [] } : undefined,
    })),
  );
};

const connect = Effect.fn("Armada.linked.connect")(function* (
  clients: Clients,
  target: PeerLinkThreadInput,
  popout: boolean,
) {
  const { registry, peers, environmentId } = clients;
  const key = { environmentId, input: target };
  const view = AsyncResult.getOrElse(registry.get(peers.threadView(key)), () => null);
  const links = AsyncResult.getOrElse(
    registry.get(peers.names({ environmentId, input: {} })),
    () => null,
  );
  const name = links?.links.find((row) => row.environmentId === target.environmentId);
  if (
    popout ||
    !name ||
    !view?.thread.projection ||
    view.error ||
    !registry.get(peers.pairClient.permissionAtom(environmentId))
  ) {
    return { error: "Reopen the conversation in a window that can manage connections." };
  }
  const onboarding = yield* ConnectionOnboarding.ConnectionOnboarding;
  const issued = yield* peers.pairClient
    .run(registry, { environmentId, input: { environmentId: target.environmentId } })
    .pipe(Effect.orElseSucceed(() => null));
  if (issued && issued.environmentId !== target.environmentId)
    return { error: "The linked machine changed. Open the link again." };
  // Only this process receives the one-time credential. The desktop gets a status and a safe origin.
  const run = Effect.runPromiseWith(yield* Effect.context<never>());
  const outcome = yield* Effect.promise((signal) =>
    connectLinkedEnvironment({
      label: name.label,
      requestPairing: () => Promise.resolve(issued),
      reaches: (host) =>
        address(host)
          ? run(onboarding.reaches({ host, environmentId: target.environmentId }), {
              signal,
            })
          : Promise.resolve(false),
      pair: ({ host, pairingCode }) =>
        run(
          onboarding
            .registerPairing({ host, pairingCode, expectedEnvironmentId: target.environmentId })
            .pipe(
              Effect.match({
                onFailure: () => false,
                onSuccess: (id) => id === target.environmentId,
              }),
            ),
          { signal },
        ),
    }),
  );
  if (outcome.type === "manual") return { manual: true, host: address(outcome.host ?? "") };
  if (outcome.type === "unreachable")
    return {
      error: "This desktop cannot reach the other machine. Check its network and try again.",
    };
  return { paired: true };
});

export function handle(
  clients: Clients,
  id: number,
  request: typeof Request.Type,
  popout: boolean,
) {
  const { registry, peers, environmentId } = clients;
  const input = request.target;
  switch (request.type) {
    case "observe":
      return observe(clients, id, input, popout);
    case "history": {
      const view = registry.get(peers.threadView({ environmentId, input }));
      if (AsyncResult.isSuccess(view)) view.value.loadEarlier();
      return Stream.empty;
    }
    case "detail": {
      const itemId = request.itemId;
      const query = peers.threadItem({ environmentId, input: { ...input, itemId } });
      return AtomRegistry.toStream(registry, query).pipe(
        Stream.filter((result) => !AsyncResult.isInitial(result) && !result.waiting),
        Stream.take(1),
        Stream.map((result) => {
          const item = AsyncResult.getOrElse(result, () => null)?.item;
          if (!item || item.id !== itemId)
            return { type: "linkedDetail", id, error: "The full item is unavailable." };
          const row = content(item, "inherited");
          return {
            type: "linkedDetail",
            id,
            text: row.text,
            detail: "detail" in row ? row.detail : undefined,
          };
        }),
      );
    }
    case "pair":
      return Stream.fromEffect(connect(clients, input, popout)).pipe(
        Stream.map((result) => ({ type: "linkedPair", id, ...result })),
      );
  }
}
