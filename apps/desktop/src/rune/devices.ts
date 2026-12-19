import { managedCapabilityDenial } from "@t3tools/client-runtime/contract-labels";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { createEnvironmentSessionAtoms } from "@t3tools/client-runtime/state/session";
import {
  AuthAccessReadScope,
  AuthAccessWriteScope,
  AuthGrantScopes,
  AuthSessionId,
  AuthStandardClientScopes,
  AuthTerminalOperateScope,
  AuthTerminalReadScope,
  AuthRelayConfigureScope,
  type AdvertisedEndpoint,
  type AuthAccessSnapshot,
  type AuthClientMetadata,
  type AuthGrantScope,
  type AuthSessionState,
  type ServerDirectEndpoint,
  TrimmedNonEmptyString,
  sessionGrantsScope,
} from "@t3tools/contracts";
import { AUTH_SCOPE_OPTIONS, READ_ONLY_CLIENT_SCOPES } from "@t3tools/shared/authScopeOptions";
import { listensOnLoopback, normalizeHostname } from "@t3tools/shared/hostClassification";
import { setPairingTokenOnUrl } from "@t3tools/shared/remote";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AtomRegistry } from "effect/reactivity";
import { mSource } from "gt-i18n";
import type { Clients } from "./clients.ts";

const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("observe") }),
  Schema.Struct({
    type: Schema.Literal("create"),
    label: Schema.optionalKey(TrimmedNonEmptyString),
    scopes: AuthGrantScopes.check(Schema.isMinLength(1)),
  }),
  Schema.Struct({ type: Schema.Literals(["revokeLink", "approve"]), id: TrimmedNonEmptyString }),
  Schema.Struct({ type: Schema.Literal("revokeSession"), sessionId: AuthSessionId }),
  Schema.Struct({ type: Schema.Literal("revokeOtherSessions") }),
  Schema.Struct({
    type: Schema.Literal("forgetDevice"),
    proofKeyThumbprint: TrimmedNonEmptyString,
  }),
]);
export const Command = Schema.Struct({ action: Schema.Literal("devices"), request: Request });

const writable = (state: AuthSessionState | null) =>
  state !== null && sessionGrantsScope(state, AuthAccessWriteScope);
const canDelegate = (state: AuthSessionState, scope: AuthGrantScope) =>
  state.authenticated && (state.permissions ?? state.scopes ?? []).includes(scope);

export function canPair(state: AuthSessionState | null, scopes: readonly AuthGrantScope[]) {
  return (
    state !== null &&
    writable(state) &&
    scopes.length > 0 &&
    scopes.every((scope) => canDelegate(state, scope)) &&
    (!scopes.includes(AuthTerminalOperateScope) || scopes.includes(AuthTerminalReadScope))
  );
}

class AccessDenied extends Schema.TaggedError<AccessDenied>()("AccessDenied", {
  message: Schema.String,
}) {}
const denied = (message: string) => new AccessDenied({ message });

function machine({ client }: { readonly client?: AuthClientMetadata | undefined }) {
  return (
    client?.label ||
    [client?.browser, client?.os].filter(Boolean).join(" · ") ||
    client?.deviceType ||
    "Unknown device"
  );
}
const standard = new Set<AuthGrantScope>(AuthStandardClientScopes);
const readOnly = new Set<AuthGrantScope>(READ_ONLY_CLIENT_SCOPES);

const accessTime = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
const formatTime = (at: DateTime.Utc) => accessTime.format(DateTime.toEpochMillis(at));

function summarize(data: AuthAccessSnapshot, state: AuthSessionState, denial: string | undefined) {
  return {
    writable: writable(state),
    denial,
    scopes: AUTH_SCOPE_OPTIONS.map(({ scope, title, description }) => ({
      id: scope,
      title: mSource(title),
      description: mSource(description),
      standard: standard.has(scope),
      readOnly: readOnly.has(scope),
      admin: scope === AuthRelayConfigureScope,
      terminal: scope === AuthTerminalOperateScope,
      requires: scope === AuthTerminalOperateScope ? AuthTerminalReadScope : undefined,
      allowed:
        canDelegate(state, scope) &&
        (scope !== AuthTerminalOperateScope || canDelegate(state, AuthTerminalReadScope)),
    })),
    links: data.pairingLinks.map(
      ({ id, label, scopes, permissions, expiresAt, connectDeviceRequest }) => ({
        id,
        name: connectDeviceRequest ? machine(connectDeviceRequest) : (label ?? "Pairing link"),
        code: connectDeviceRequest?.verificationCode,
        expires: formatTime(expiresAt),
        expiresAt: DateTime.toEpochMillis(expiresAt),
        scopes: permissions ?? scopes,
      }),
    ),
    sessions: data.clientSessions.map(
      ({
        sessionId,
        client,
        current,
        connected,
        lastConnectedAt,
        issuedAt,
        expiresAt,
        scopes,
        permissions,
      }) => ({
        id: sessionId,
        name: machine({ client }),
        current,
        connected,
        ip: client.ipAddress,
        lastSeen: lastConnectedAt === null ? undefined : formatTime(lastConnectedAt),
        issued: formatTime(issuedAt),
        expires: formatTime(expiresAt),
        scopes: permissions ?? scopes,
      }),
    ),
    devices:
      data.connectDevices?.map(({ proofKeyThumbprint, verificationCode, client, approvedAt }) => ({
        id: proofKeyThumbprint,
        name: machine({ client }),
        code: verificationCode,
        approved: formatTime(approvedAt),
      })) ?? [],
  };
}

export function pairingTargets(
  direct: readonly Pick<ServerDirectEndpoint, "httpBaseUrl">[],
  origin: string | undefined,
  credential: string,
) {
  const seen = new Set<string>();
  const targets: { origin: string; url: string; local: boolean }[] = [];
  const add = (raw: string, fromServer: boolean) => {
    const base = URL.parse(raw);
    if (
      !base ||
      (base.protocol !== "http:" && base.protocol !== "https:") ||
      base.username ||
      base.password ||
      seen.has(base.origin)
    )
      return;
    const host = normalizeHostname(base.hostname);
    const local =
      listensOnLoopback(host) ||
      host.endsWith(".localhost") ||
      /^::ffff:7f[0-9a-f]{2}:/u.test(host);
    if (fromServer && local) return;
    const token = setPairingTokenOnUrl(new URL("/pair", base.origin), credential);
    seen.add(base.origin);
    targets.push({ origin: base.origin, url: token.href, local });
  };
  for (const endpoint of direct) add(endpoint.httpBaseUrl, true);
  if (origin) add(origin, false);
  return targets;
}
export function make(
  { runtime, registry, environmentId, server, auth }: Clients,
  advertised: Effect.Effect<readonly AdvertisedEndpoint[]>,
  origin: Effect.Effect<string | undefined>,
) {
  const sessions = createEnvironmentSessionAtoms(runtime);
  const session = sessions.sessionStateValueAtom(environmentId);
  const config = server.configValueAtom(environmentId);
  const observe = AtomRegistry.toStreamResult(
    registry,
    sessions.sessionStateAtom(environmentId),
  ).pipe(
    Stream.mapEffect((value) =>
      sessionGrantsScope(value, AuthAccessReadScope)
        ? Effect.succeed(value)
        : Effect.fail(denied("This session cannot view client access.")),
    ),
    Stream.switchMap((value) => {
      return AtomRegistry.toStreamResult(
        registry,
        auth.accessChanges({ environmentId, input: null }),
      ).pipe(
        Stream.zipLatest(AtomRegistry.toStream(registry, config)),
        Stream.map(([event, serverConfig]) =>
          event.type === "snapshot"
            ? summarize(
                event.payload,
                value,
                managedCapabilityDenial(serverConfig?.managedPolicy, "remoteClients"),
              )
            : undefined,
        ),
        Stream.filter((data) => data !== undefined),
      );
    }),
  );
  const perform = Effect.fn("Armada.devices.perform")(function* (
    request: Exclude<typeof Request.Type, { type: "observe" }>,
  ) {
    const state = registry.get(session);
    if (!state || !writable(state))
      return yield* denied("This session cannot change client access.");
    switch (request.type) {
      case "create": {
        const info = registry.get(config);
        const reason = managedCapabilityDenial(info?.managedPolicy, "remoteClients");
        if (reason) return yield* denied(reason);
        if (!canPair(state, request.scopes))
          return yield* denied("Choose only permissions granted to this session.");
        const base = yield* origin;
        const targets = (yield* advertised).filter(
          (endpoint) => endpoint.status !== "unavailable" && endpoint.reachability !== "loopback",
        );
        const { id, credential, expiresAt } = yield* auth.createPairingCredential.run(registry, {
          environmentId,
          input: { ...(request.label ? { label: request.label } : {}), scopes: request.scopes },
        });
        return {
          invite: {
            id,
            credential,
            expiresAt: DateTime.toEpochMillis(expiresAt),
            expires: formatTime(expiresAt),
            targets: pairingTargets(
              [...targets, ...(info?.directEndpoints ?? [])],
              base,
              credential,
            ),
          },
        };
      }
      case "approve": {
        const { approved } = yield* auth.approveConnectDevice.run(registry, {
          environmentId,
          input: { pairingLinkId: request.id },
        });
        if (!approved) return yield* denied("The request is no longer available.");
        return {};
      }
      case "revokeLink":
        yield* auth.revokePairingLink.run(registry, { environmentId, input: { id: request.id } });
        return {};
      case "revokeSession":
        if (request.sessionId === state.sessionId)
          return yield* denied("Cannot revoke this window’s own session.");
        yield* auth.revokeClient.run(registry, {
          environmentId,
          input: { sessionId: request.sessionId },
        });
        return {};
      case "revokeOtherSessions":
        yield* auth.revokeOtherClients.run(registry, { environmentId, input: null });
        return {};
      case "forgetDevice":
        yield* auth.revokeConnectDevice.run(registry, {
          environmentId,
          input: { proofKeyThumbprint: request.proofKeyThumbprint },
        });
        return {};
    }
  });
  return (id: number, request: typeof Request.Type) => {
    const failure = (cause: unknown) =>
      Stream.make({
        type: "devices",
        id,
        error: thrownErrorMessage(cause) ?? "Could not update device access.",
      });
    if (request.type === "observe")
      return observe.pipe(
        Stream.map((data) => ({ type: "devices", id, data })),
        Stream.catch(failure),
      );
    return Stream.fromEffect(perform(request)).pipe(
      Stream.map((out) => ({ type: "devices", id, ...out })),
      Stream.catch(failure),
    );
  };
}
