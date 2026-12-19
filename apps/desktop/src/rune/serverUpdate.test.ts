import { assert, it } from "@effect/vitest";
import { AuthEnvironmentMaintainScope, type AuthSessionState } from "@t3tools/contracts";
import { offer } from "./serverUpdate.ts";

const config = (serverVersion: string, capabilities: object) =>
  ({ environment: { serverVersion, capabilities } }) as Parameters<typeof offer>[0];
const session = (permissions: ReadonlyArray<string>) =>
  ({ authenticated: true, permissions }) as unknown as AuthSessionState;

it("offers an update only to a connection that may maintain the server", () => {
  const launcher = config("0.1.10", { serverSelfUpdate: "boot-service" });
  const readOnly = offer(launcher, session([]), "0.1.17");
  assert.isUndefined(readOnly?.update);
  assert.equal(readOnly?.note, "This connection cannot update this server.");
  assert.isUndefined(offer(launcher, null, "0.1.17")?.update);
  assert.isTrue(offer(launcher, session([AuthEnvironmentMaintainScope]), "0.1.17")?.update);
  assert.isNull(offer(config("0.1.17", { serverSelfUpdate: "boot-service" }), null, "0.1.17"));
  // A server that cannot update itself still gets its command, as on the web.
  const manual = offer(config("0.1.10", {}), session([]), "0.1.17");
  assert.equal(manual?.copy?.command, "npx t3@0.1.17");
});
