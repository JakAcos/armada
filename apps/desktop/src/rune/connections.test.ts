import { assert, it } from "@effect/vitest";
import { EnvironmentId } from "@t3tools/contracts";
import * as Option from "effect/Option";
import { decode } from "./commands.ts";
import { addressedTo, resolveSwitch } from "./connections.ts";

it("rejects buffered frames after a switch, even when two environments use the same project ids", () => {
  const primary = EnvironmentId.make("this-computer");
  const a = EnvironmentId.make("first");
  const b = EnvironmentId.make("second");
  const message = { id: 4, command: { action: "project", projectId: "app", title: "new title" } };
  const local = Option.getOrThrow(decode(JSON.stringify(message)));
  const remote = Option.getOrThrow(decode(JSON.stringify({ ...message, environmentId: a })));
  assert.isTrue(addressedTo(local, primary, primary));
  assert.isFalse(addressedTo(local, a, primary));
  assert.isTrue(addressedTo(remote, a, primary));
  assert.isFalse(addressedTo(remote, b, primary));
  assert.isFalse(addressedTo(remote, primary, primary));
  assert.isTrue(Option.isNone(decode(JSON.stringify({ ...message, environmentId: "" }))));
});

it("keeps the current session when its replacement is removed, disabled or unavailable", () => {
  assert.isDefined(resolveSwitch(undefined));
  assert.isDefined(resolveSwitch({ enabled: false }));
  assert.equal(
    resolveSwitch({ enabled: true, unsupportedReason: "unsupported platform" }),
    "unsupported platform",
  );
  assert.isUndefined(resolveSwitch({ enabled: true }));
});
