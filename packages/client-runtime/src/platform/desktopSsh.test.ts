import { assert, it } from "@effect/vitest";
import { parseTarget } from "./desktopSsh.ts";

it("parses SSH aliases and URIs while honoring explicit login and port fields", () => {
  const parse = (host: string, username = "", port = "") => parseTarget({ host, username, port });
  assert.deepStrictEqual(parse(" build-alias "), {
    hostname: "build-alias",
    alias: "build-alias",
    port: null,
    username: null,
  });
  assert.deepStrictEqual(parse("ssh://dev%40company@[::1]:8022/"), {
    hostname: "::1",
    alias: "::1",
    username: "dev@company",
    port: 8022,
  });
  assert.deepStrictEqual(parse("old@build:22", "team", "2022"), {
    alias: "build",
    hostname: "build",
    username: "team",
    port: 2022,
  });
  assert.throws(() => parse("user@"), /host or alias/i);
  assert.throws(() => parse("work:65536"), /port/i);
  assert.throws(() => parse("work", "", "-1"), /port/i);
});
