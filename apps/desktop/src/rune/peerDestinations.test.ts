import { assert, it } from "@effect/vitest";
import { EnvironmentId } from "@t3tools/contracts";
import type { LinkableMachine } from "@t3tools/client-runtime/link-request";
import { address, confirmedTarget, destinations } from "./peerDestinations.ts";

const machine = {
  environmentId: EnvironmentId.make("lab"),
  label: "Studio",
  connected: true,
  connectOnly: false,
  linked: false,
  saved: null,
  machine: "mac-studio",
  urls: ["https://studio.example"],
} satisfies LinkableMachine;

it("only issues codes to unambiguous saved origins and rejects route changes at confirmation", () => {
  const [known] = destinations({ url: "https://studio.example/work" }, [machine], [], () => true);
  assert.isDefined(known);
  assert.isTrue(known!.mint);
  assert.deepEqual(confirmedTarget(known!, { origins: machine.urls }), machine.urls);
  assert.isUndefined(confirmedTarget(known!, { origins: ["https://other.example"] }));
  const [ambiguous] = destinations(
    { url: "https://studio.example" },
    [machine, { ...machine, environmentId: EnvironmentId.make("other") }],
    [],
    () => true,
  );
  assert.isFalse(ambiguous!.mint);
  assert.isUndefined(ambiguous!.environmentId);
  const [spoof] = destinations(
    { url: "https://studio.example@other.example/work", environmentId: machine.environmentId },
    [machine],
    [],
    () => true,
  );
  assert.isFalse(spoof!.mint);
  assert.equal(spoof!.name, "https://other.example");
  assert.isUndefined(confirmedTarget(spoof!, { origins: [], address: "https://studio.example" }));
  assert.deepEqual(confirmedTarget(spoof!, { origins: [], address: "https://other.example" }), [
    "https://other.example",
  ]);
});

it("requires an explicit origin for manual links and never accepts credentials in an address", () => {
  assert.equal(address("http://build.lab.ts.net:3773"), "http://build.lab.ts.net:3773");
  assert.equal(address("http://[::1]:3629/"), "http://[::1]:3629");
  for (const value of [
    "http://192.168.75.1:3773",
    "http://100.64.0.3:3773",
    "http://a:b@host",
    "https://host/?token=token",
    "https://host#code",
    "https://host/path",
    "ssh://host",
  ]) {
    assert.isUndefined(address(value));
  }
});
