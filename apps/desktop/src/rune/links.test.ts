import { assert, it } from "@effect/vitest";
import { buildPairingAppLink } from "@t3tools/shared/remote";
import { EnvironmentId, ThreadId } from "@t3tools/contracts";
import { inspect } from "./links.ts";

const empty = { projects: [], threads: [] };
const read = (url: string) => inspect({ type: "url", url }, empty, []);

it("classifies app links before web navigation and only offers visible prompt text", () => {
  const link = read("armada://new?prompt=Run%E2%80%8B%20the%20checks&provider=none");
  assert.equal(link?.kind, "draft");
  if (link?.kind !== "draft") return;
  assert.deepEqual(link.prompt, { text: "Run the checks", hiddenCharacters: 1 });
  assert.isTrue(link.fallback);
  assert.deepEqual(read("t3code://threads/host/one%20two?prompt=next%3F"), {
    kind: "thread",
    environmentId: EnvironmentId.make("host"),
    threadId: ThreadId.make("one two"),
    prompt: { text: "next?", hiddenCharacters: 0 },
  });
  assert.equal(read("https://example.org/new?prompt=Hello")?.kind, "web");
  assert.isNull(read("armada://threads/host/%A0"));
  assert.isNull(read("armada://new?prompt="));
});

it("identifies the real pairing destination and rejects other protocols and private URL credentials", () => {
  const pairingUrl = "http://127.0.0.1:3123/#token=example";
  const link = read(buildPairingAppLink(pairingUrl));
  assert.deepEqual(link, { kind: "pair", origin: "http://127.0.0.1:3123", pairingUrl });
  assert.deepEqual(read(pairingUrl), link);
  const direct = "http://127.0.0.1:3123/pair#token=example";
  assert.deepEqual(read(direct), {
    kind: "pair",
    origin: "http://127.0.0.1:3123",
    pairingUrl: direct,
  });
  assert.equal(read("https://example.org/report#token=example")?.kind, "web");
  for (const value of [
    buildPairingAppLink("http://127.0.0.1:3123/"),
    "armada://connect?token=example",
    "https://alice:password@example.org",
    "javascript:alert(1)",
    "file:///outside.html",
    "armada://x@new?prompt=run",
  ])
    assert.isNull(read(value));
  assert.equal(inspect({ type: "file", path: "/draft/notes.html" }, empty, [])?.kind, "file");
  for (const path of [
    "report.pdf",
    "/draft/notes.xhtml",
    "/draft/x.html/notes",
    "/draft/notes.txt",
    "/draft/bad\0.pdf",
  ])
    assert.isNull(inspect({ type: "file", path }, empty, []));
});
