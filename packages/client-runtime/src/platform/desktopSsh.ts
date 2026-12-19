import {
  AuthStandardClientScopes,
  type AuthAccessTokenResult,
  type AuthSessionState,
  type DesktopSshEnvironmentTarget,
  type DesktopSshEnvironmentBootstrap,
  type EnvironmentId,
  type ExecutionEnvironmentDescriptor,
} from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import { type M, msg, mSource } from "gt-i18n";
import { ConnectionBlockedError, type ConnectionAttemptError } from "../connection/model.ts";

type Attempt<A> = Effect.Effect<A, ConnectionAttemptError>;

export interface Transport {
  readonly version: string;
  readonly resolve: Effect.Effect<M>;
  readonly ensure: (
    target: DesktopSshEnvironmentTarget,
    issuePairingToken: boolean,
    claimTunnel: boolean,
  ) => Attempt<DesktopSshEnvironmentBootstrap>;
  readonly finishClaim: (claim: string, retain: boolean) => Effect.Effect<void>;
  readonly describe: (url: string) => Attempt<ExecutionEnvironmentDescriptor>;
  readonly pair: (url: string, credential: string) => Attempt<AuthAccessTokenResult>;
  readonly session: (url: string, token: string) => Attempt<AuthSessionState>;
}

function decodeSshUriUsername(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

export function parseTarget(
  input: {
    readonly host: string;
    readonly username: string;
    readonly port: string;
  },
  resolve: M = mSource,
): DesktopSshEnvironmentTarget {
  const rawHost = input.host.trim();
  if (rawHost.length === 0) {
    throw new Error(resolve(msg("SSH host or alias is required.")));
  }

  // `ssh` also accepts its URI form, ssh://[user@]host[:port][/], with a percent-encoded user.
  const sshUri = /^ssh:\/\/(.*?)\/?$/iu.exec(rawHost);
  let hostname = sshUri ? sshUri[1]! : rawHost;
  let username = input.username.trim() || null;
  let port: number | null = null;

  const atIndex = hostname.lastIndexOf("@");
  if (atIndex > 0) {
    const inlineUsername = hostname.slice(0, atIndex).trim();
    hostname = hostname.slice(atIndex + 1).trim();
    if (!username && inlineUsername.length > 0) {
      username = sshUri ? decodeSshUriUsername(inlineUsername) : inlineUsername;
    }
  }

  const bracketedHostMatch = /^\[([^\]]+)\](?::(\d+))?$/u.exec(hostname);
  if (bracketedHostMatch) {
    hostname = bracketedHostMatch[1]!.trim();
    if (bracketedHostMatch[2]) {
      port = Number.parseInt(bracketedHostMatch[2], 10);
    }
  } else {
    const colonSegments = hostname.split(":");
    if (colonSegments.length === 2 && /^\d+$/u.test(colonSegments[1] ?? "")) {
      hostname = colonSegments[0]!.trim();
      port = Number.parseInt(colonSegments[1]!, 10);
    }
  }

  const rawPort = input.port.trim();
  if (rawPort.length > 0) {
    port = /^\d+$/u.test(rawPort) ? Number.parseInt(rawPort, 10) : Number.NaN;
  }

  if (hostname.length === 0) {
    throw new Error(resolve(msg("SSH host or alias is required.")));
  }

  if (port !== null && (!Number.isInteger(port) || port <= 0 || port > 65_535)) {
    throw new Error(resolve(msg("SSH port must be between 1 and 65535.")));
  }

  return {
    alias: hostname,
    hostname,
    username,
    port,
  };
}

export const provision = Effect.fn("clientRuntime.desktopSsh.provisionDesktop")(function* (
  transport: Transport,
  target: DesktopSshEnvironmentTarget,
  expectedEnvironmentId?: EnvironmentId,
  claimTunnel = false,
) {
  return yield* Effect.uninterruptibleMask((restore) =>
    Effect.gen(function* () {
      const bootstrap = yield* restore(transport.ensure(target, true, claimTunnel));
      const claim = bootstrap.tunnelClaim;
      const provisioned = yield* restore(
        authenticate(transport, bootstrap, expectedEnvironmentId),
      ).pipe(
        Effect.onExit((exit) =>
          Exit.isFailure(exit) && claim !== undefined
            ? transport.finishClaim(claim, false)
            : Effect.void,
        ),
      );
      if (claim === undefined) return provisioned;
      return {
        ...provisioned,
        finishTunnelClaim: (retain: boolean) => transport.finishClaim(claim, retain),
      };
    }),
  );
});

const authenticate = Effect.fn("clientRuntime.desktopSsh.authenticateDesktop")(function* (
  transport: Transport,
  bootstrap: DesktopSshEnvironmentBootstrap,
  expectedEnvironmentId: EnvironmentId | undefined,
) {
  const m = yield* transport.resolve;
  const pairingToken = bootstrap.pairingToken;
  if (pairingToken === null) {
    return yield* new ConnectionBlockedError({
      reason: "authentication",
      detail: m(msg("The SSH environment did not issue a pairing credential.")),
    });
  }
  const descriptor = yield* transport.describe(bootstrap.httpBaseUrl);
  if (expectedEnvironmentId !== undefined && descriptor.environmentId !== expectedEnvironmentId) {
    return yield* new ConnectionBlockedError({
      reason: "configuration",
      detail: m(
        msg`That host reaches ${{ label: descriptor.label }}, a different machine. Add it as its own environment instead.`,
      ),
    });
  }
  const access = yield* transport.pair(bootstrap.httpBaseUrl, pairingToken).pipe(
    Effect.mapError((error) => {
      // A reused remote server on another build can fail to decode the grant
      // the desktop's runner just minted, and answers 500 on every retry.
      if (
        error._tag === "ConnectionBlockedError" ||
        descriptor.serverVersion === transport.version ||
        !error.detail.includes("[ssh_http:500]")
      ) {
        return error;
      }
      return new ConnectionBlockedError({
        reason: "configuration",
        detail: m(
          msg`${{ label: descriptor.label }} runs T3 Code ${{ serverVersion: descriptor.serverVersion }}, but this desktop is ${{ appVersion: transport.version }}, and that server could not accept its pairing. Restart the T3 server on ${{ label: descriptor.label }} so it runs ${{ appVersion: transport.version }}, then retry.`,
        ),
      });
    }),
  );
  return {
    environmentId: descriptor.environmentId,
    label: descriptor.label,
    bootstrap,
    bearerToken: access.access_token,
  };
});

/** Reuses SSH pairing tokens with all standard scopes to avoid adding a session on each connection. */
export const prepare = Effect.fn("clientRuntime.desktopSsh.prepareDesktop")(function* (
  transport: Transport,
  input: {
    readonly target: DesktopSshEnvironmentTarget;
    readonly expectedEnvironmentId: EnvironmentId;
    readonly bearerToken?: string;
  },
) {
  const m = yield* transport.resolve;
  const bearerToken = input.bearerToken;
  if (bearerToken !== undefined) {
    const bootstrap = yield* transport.ensure(input.target, false, false);
    // Check identity before sending saved credentials or pairing.
    const descriptor = yield* transport.describe(bootstrap.httpBaseUrl);
    if (descriptor.environmentId !== input.expectedEnvironmentId) {
      return yield* new ConnectionBlockedError({
        reason: "configuration",
        detail: m(
          msg`That host reaches ${{ label: descriptor.label }}, a different machine. Add it as its own environment instead.`,
        ),
      });
    }
    const session = yield* transport.session(bootstrap.httpBaseUrl, bearerToken);
    // Stored grants never widen; re-pair tokens missing newer standard scopes.
    const granted = session.permissions ?? session.scopes ?? [];
    if (
      session.authenticated &&
      AuthStandardClientScopes.every((scope) => granted.includes(scope))
    ) {
      return { bootstrap, bearerToken };
    }
  }
  const provisioned = yield* provision(transport, input.target, input.expectedEnvironmentId);
  return { bootstrap: provisioned.bootstrap, bearerToken: provisioned.bearerToken };
});
