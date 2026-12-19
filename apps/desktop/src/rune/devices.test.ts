import { assert, it } from "@effect/vitest";
import {
  type AuthSessionState,
  AuthStandardClientScopes,
  AuthRelayConfigureScope,
  AuthAccessWriteScope,
  AuthOrchestrationReadScope,
  AuthTerminalOperateScope,
  AuthTerminalReadScope,
} from "@t3tools/contracts";
import { getPairingTokenFromUrl } from "@t3tools/shared/remote";
import { READ_ONLY_CLIENT_SCOPES } from "@t3tools/shared/authScopeOptions";
import { canPair, pairingTargets } from "./devices.ts";

it("limits a pairing to effective grants, including the terminal read prerequisite", () => {
  const session: AuthSessionState = {
    authenticated: true,
    auth: {
      policy: "desktop-managed-local",
      bootstrapMethods: ["desktop-bootstrap"],
      sessionMethods: ["bearer-access-token"],
      sessionCookieName: "test",
    },
    scopes: AuthStandardClientScopes,
    permissions: [AuthAccessWriteScope, AuthOrchestrationReadScope],
  };
  assert.isFalse(canPair(session, AuthStandardClientScopes));
  assert.isTrue(canPair(session, [AuthOrchestrationReadScope]));
  const standard = { ...session, permissions: AuthStandardClientScopes };
  assert.isTrue(canPair(standard, READ_ONLY_CLIENT_SCOPES));
  assert.isFalse(canPair(standard, [AuthRelayConfigureScope]));
  assert.isFalse(canPair(standard, [AuthTerminalOperateScope]));
  assert.isTrue(canPair(standard, [AuthTerminalOperateScope, AuthTerminalReadScope]));
  assert.isFalse(canPair({ ...standard, authenticated: false }, READ_ONLY_CLIENT_SCOPES));
  assert.isFalse(
    canPair({ ...standard, permissions: READ_ONLY_CLIENT_SCOPES }, READ_ONLY_CLIENT_SCOPES),
  );
});

it("shares only usable HTTP origins and keeps the one-time code in the fragment", () => {
  const targets = pairingTargets(
    [
      "http://127.0.0.2:4222",
      "http://[::1]",
      "http://[::ffff:127.0.0.1]",
      "http://[::]",
      "http://127.example.org",
      "http://tools.localhost.",
      "data:text/html,hi",
      "https://user@home.test",
      "invalid",
      "https://home.test/a?q=42#keep",
      "https://home.test/",
    ].map((httpBaseUrl) => ({ kind: "lan", httpBaseUrl })),
    "http://127.0.0.1:6222",
    "CODE-1234",
  );
  assert.deepStrictEqual(
    targets.map((t) => [t.origin, t.local]),
    [
      ["http://127.example.org", false],
      ["https://home.test", false],
      ["http://127.0.0.1:6222", true],
    ],
  );
  for (const t of targets) {
    const url = new URL(t.url);
    assert.equal(getPairingTokenFromUrl(url), "CODE-1234");
    assert.equal(url.pathname, "/pair");
    assert.equal(url.search, "");
  }
});
