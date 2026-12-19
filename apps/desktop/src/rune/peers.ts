import {
  linkableMachines,
  linkRequestAnswerInput,
  linkRequestDefaultAccess,
  linkRequestDisplay,
  linkRequestFailureMessage,
  linkRequestTargetName,
  offersLinkedEnvironments,
  type LinkRequestItem,
} from "@t3tools/client-runtime/link-request";
import { createEnvironmentCatalogAtoms } from "@t3tools/client-runtime/state/connections";
import { createPeerPairingCodeCommand } from "@t3tools/client-runtime/state/peerPairingCode";
import { peerLinkHealth } from "@t3tools/client-runtime/state/peerLinks";
import { createEnvironmentPresentationAtoms } from "@t3tools/client-runtime/state/presentation";
import { createEnvironmentSessionAtoms } from "@t3tools/client-runtime/state/session";
import { EnvironmentThreads } from "@t3tools/client-runtime/state/threads";
import {
  AuthAccessReadScope,
  AuthAccessWriteScope,
  AuthMcpClientAccess,
  EnvironmentId,
  type OrchestrationV2ProjectedTurnItem,
  type PeerLinkSummary,
  sessionGrantsScope,
  ThreadId,
  TrimmedNonEmptyString,
  TurnItemId,
} from "@t3tools/contracts";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";
import { address, confirmedTarget, destinations } from "./peerDestinations.ts";

const Card = Schema.Struct({ threadId: ThreadId, itemId: TurnItemId });
const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("address"), value: TrimmedNonEmptyString }),
  Schema.Struct({ type: Schema.Literal("refresh") }),
  Schema.Struct({ type: Schema.Literal("observe"), card: Schema.optionalKey(Card) }),
  Schema.Struct({ type: Schema.Literal("decline"), card: Card }),
  Schema.Struct({ type: Schema.Literal("use"), card: Card, environmentId: EnvironmentId }),
  Schema.Struct({ type: Schema.Literal("unlink"), environmentId: EnvironmentId }),
  Schema.Struct({
    type: Schema.Literal("link"),
    card: Schema.optionalKey(Card),
    target: TrimmedNonEmptyString,
    origins: Schema.Array(TrimmedNonEmptyString),
    address: Schema.optionalKey(TrimmedNonEmptyString),
    access: AuthMcpClientAccess,
    code: Schema.optionalKey(TrimmedNonEmptyString),
  }),
]);
export const Command = Schema.Struct({ action: Schema.Literal("peers"), request: Request });

const labels = {
  "read-only": "Read only",
  "approval-required": "Ask for approval",
  "auto-accept-edits": "Accept edits",
  auto: "Auto",
  "full-access": "Full access",
} satisfies Record<AuthMcpClientAccess, string>;

export function card(
  item: LinkRequestItem,
  visibility: OrchestrationV2ProjectedTurnItem["visibility"],
) {
  const display = linkRequestDisplay(item, visibility, (access) => labels[access]);
  return {
    text: item.reason,
    detail: item.url ? linkRequestTargetName(item) : item.hint,
    status: display.kind === "pending" ? "pending" : display.label,
    linkRequest:
      display.kind === "pending" ? { access: linkRequestDefaultAccess(item) } : undefined,
  };
}

const failure = (message: string) => ({ _tag: "PeerConsentError" as const, message });
const pending = Effect.fn("Armada.peers.pending")(function* (
  environmentId: EnvironmentId,
  { threadId, itemId }: typeof Card.Type,
) {
  const threads = yield* EnvironmentThreads.EnvironmentThreads;
  const current = Option.getOrNull(
    yield* Stream.runHead(threads.changes({ environmentId, threadId })),
  );
  const row =
    current?.status === "live" && Option.isSome(current.data)
      ? current.data.value.visibleTurnItems.find((entry) => entry.sourceItemId === itemId)
      : undefined;
  const item = row?.item;
  if (
    row?.visibility !== "local" ||
    item?.threadId !== threadId ||
    item.type !== "link_request" ||
    item.linkStatus !== "pending"
  )
    return yield* Effect.fail(failure("This link request is no longer pending."));
  return item;
});

function describe(link: PeerLinkSummary, now: DateTime.Utc) {
  const health = peerLinkHealth(link, now);
  return {
    id: link.environmentId,
    name: link.label,
    origins: link.urls.flatMap((url) => address(url) ?? []),
    access: link.access,
    expires: DateTime.formatIso(link.expiresAt),
    status: health.kind,
    detail: "detail" in health ? health.detail : undefined,
  };
}

export function make({ environmentId, registry, runtime, server, peers }: Clients) {
  const catalog = createEnvironmentCatalogAtoms(runtime);
  const { presentationsAtom } = createEnvironmentPresentationAtoms({
    catalogValueAtom: catalog.catalogValueAtom,
    stateAtom: catalog.stateAtom,
    serverConfigValueAtom: server.configValueAtom,
  });
  const sessions = createEnvironmentSessionAtoms(runtime);
  const mint = createPeerPairingCodeCommand(runtime);
  const list = peers.list({ environmentId, input: {} });
  const writable = peers.link.permissionAtom(environmentId);
  const answering = peers.answerRequest.permissionAtom(environmentId);
  const remove = peers.unlink.permissionAtom(environmentId);
  const allowed = Atom.make((get) => {
    const state = get(sessions.sessionStateValueAtom(environmentId));
    return (
      offersLinkedEnvironments(get(server.configValueAtom(environmentId))) &&
      !!state &&
      sessionGrantsScope(state, AuthAccessReadScope)
    );
  });
  const choices = Atom.make((get) => {
    const links = get(list);
    if (!AsyncResult.isSuccess(links)) return null;
    const machines = linkableMachines({
      threadEnvironmentId: environmentId,
      links: links.value.links,
      environments: [...get(presentationsAtom)].map(([id, env]) => ({ ...env, environmentId: id })),
      connect: new Map(),
    });
    const issuers = new Set<EnvironmentId>();
    for (const m of machines) {
      if (!m.connected || m.urls.length === 0 || !m.saved?.enabled) continue;
      const auth = get(sessions.sessionStateValueAtom(m.environmentId));
      if (auth && sessionGrantsScope(auth, AuthAccessWriteScope)) issuers.add(m.environmentId);
    }
    return {
      links: links.value.links,
      writable: get(writable),
      answer: get(answering),
      remove: get(remove),
      targets: (item?: LinkRequestItem) =>
        destinations(item ?? {}, machines, links.value.links, (id) => issuers.has(id)),
    };
  });

  const observe = (ref?: typeof Card.Type) =>
    Stream.unwrap(
      Effect.gen(function* () {
        const item = ref ? yield* pending(environmentId, ref) : undefined;
        const view = Atom.make((get) => {
          if (!get(allowed))
            return { error: "You cannot view linked machines in this environment." };
          if (AsyncResult.isFailure(get(list)))
            return { error: "Could not load the linked machines." };
          const state = get(choices);
          if (!state) return null;
          return { state, targets: state.targets(item) };
        });
        return AtomRegistry.toStream(registry, view).pipe(
          Stream.filter((next) => next !== null),
          Stream.mapEffect(
            Effect.fn("Armada.peers.view")(function* (next) {
              if ("error" in next) return yield* Effect.fail(failure(next.error));
              const now = yield* DateTime.now;
              const { state, targets } = next;
              return {
                links: state.links.map((link) => describe(link, now)),
                targets,
                writable: ref ? state.answer : state.writable,
                remove: state.remove,
              };
            }),
          ),
        );
      }),
    );

  const perform = Effect.fn("Armada.peers.perform")(function* (
    request: Exclude<typeof Request.Type, { type: "observe" }>,
  ) {
    if (request.type === "address") {
      const origin = address(request.value);
      if (!origin)
        return yield* Effect.fail(
          failure(
            "Use an HTTPS address without a path or credentials. HTTP is allowed on loopback and Tailscale.",
          ),
        );
      return { origin };
    }
    if (request.type === "refresh") {
      if (!registry.get(allowed))
        return yield* Effect.fail(failure("You cannot view the linked machines."));
      registry.refresh(list);
      return {};
    }
    if (request.type === "unlink") {
      const result = yield* peers.unlink.run(registry, {
        environmentId,
        input: { environmentId: request.environmentId },
      });
      return {
        notice: result.endedThere
          ? "Unlinked and signed out on the other machine."
          : "Removed here. Check the other machine’s device access to end any remaining session.",
      };
    }
    const item = request.card ? yield* pending(environmentId, request.card) : undefined;
    if (request.type === "decline" && item) {
      const input = linkRequestAnswerInput(item, { type: "decline" });
      if (!input) return yield* Effect.fail(failure("Could not decline this request."));
      yield* peers.answerRequest.run(registry, { environmentId, input });
      return {};
    }
    const state = registry.get(choices);
    if (!state || !registry.get(allowed) || !(item ? state.answer : state.writable))
      return yield* Effect.fail(failure("You cannot link machines from this connection."));
    const stale = failure("The selected machine changed. Review the destination and try again.");
    const targets = state.targets(item);
    if (request.type === "use" && item) {
      if (!targets.some((t) => t.environmentId === request.environmentId && t.access))
        return yield* Effect.fail(stale);
      const input = linkRequestAnswerInput(item, {
        type: "use-existing",
        environmentId: request.environmentId,
      });
      if (!input) return yield* Effect.fail(stale);
      yield* peers.answerRequest.run(registry, { environmentId, input });
      return {};
    }
    if (request.type !== "link") return yield* Effect.fail(stale);
    const target = targets.find((t) => t.id === request.target);
    if (!target || (item && target.access)) return yield* Effect.fail(stale);
    const origins = confirmedTarget(target, request);
    const [url, ...alternateUrls] = origins ?? [];
    if (!url || !origins)
      return yield* Effect.fail(
        failure("Review the address. Enter only the server origin, including http or https."),
      );
    const { access } = request;
    let pairingCode = request.code;
    if (!pairingCode) {
      if (!target.mint || !target.environmentId || !target.origins.length)
        return yield* Effect.fail(failure("Enter a pairing code from the other machine."));
      pairingCode = yield* mint.run(registry, {
        environmentId: target.environmentId,
        input: access,
      });
    }
    if (item) {
      const input = linkRequestAnswerInput(item, {
        type: "link",
        access,
        pairingCode,
        target: target.environmentId
          ? { environmentId: target.environmentId, label: target.name, urls: origins }
          : { url },
      });
      if (!input) return yield* Effect.fail(stale);
      yield* peers.answerRequest.run(registry, { environmentId, input });
      return {};
    }
    yield* peers.link.run(registry, {
      environmentId,
      input: {
        url,
        alternateUrls,
        access,
        pairingCode,
        ...(target.environmentId
          ? { expectedEnvironmentId: target.environmentId, expectedLabel: target.name }
          : {}),
      },
    });
    return { notice: "Linked machine." };
  });
  return (id: number, request: typeof Request.Type) => {
    const onFailure = (cause: unknown) => {
      const error =
        cause &&
        typeof cause === "object" &&
        "_tag" in cause &&
        (cause._tag === "PeerConsentError" || cause._tag === "PeerLinkError") &&
        "message" in cause &&
        typeof cause.message === "string"
          ? cause.message
          : linkRequestFailureMessage(cause);
      return Stream.make({ type: "peers", id, error });
    };
    return request.type === "observe"
      ? observe(request.card).pipe(
          Stream.map((data) => ({ type: "peers", id, data })),
          Stream.catch(onFailure),
        )
      : Stream.fromEffect(perform(request)).pipe(
          Stream.map((result) => ({ type: "peers", id, ...result })),
          Stream.catch(onFailure),
        );
  };
}
