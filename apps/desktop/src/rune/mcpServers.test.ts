import { assert, it } from "@effect/vitest";
import type { McpServerConfig } from "@t3tools/contracts";
import { configOf, draftOf } from "@t3tools/shared/mcpServerForm";
import { draftFrom, formOf } from "./mcpServers.ts";

const saved: McpServerConfig = {
  enabled: false,
  transport: {
    type: "http",
    url: "https://tracker.example/mcp",
    headers: [{ name: "Authorization", value: "", sensitive: true, valueRedacted: true }],
    oauth: {
      clientId: "t3",
      clientSecret: { value: "", sensitive: true, valueRedacted: true },
    },
  },
};

// The native form only sees what it edits, so a save must not lose the secrets it never saw.
it("keeps saved secrets and the sign-in client through a native edit", () => {
  const base = draftOf("tracker", saved.transport);
  const form = formOf(base);
  assert.deepStrictEqual(form.variables, [
    { name: "Authorization", value: "", sensitive: true, savedAs: "Authorization" },
  ]);
  assert.deepStrictEqual(configOf(draftFrom(base, form, false), saved), saved);

  const renamed = draftFrom(
    base,
    {
      ...form,
      kind: "stdio",
      variables: [
        { name: "X-Token", value: "", sensitive: true, savedAs: "Authorization" },
        { name: "X-Other", value: "", sensitive: true, savedAs: "Elsewhere" },
        { name: "X-New", value: "typed", sensitive: true },
      ],
    },
    false,
  );
  const config = configOf(renamed, saved);
  assert.strictEqual(config.transport.type, "http");
  if (config.transport.type !== "http") return;
  assert.deepStrictEqual(
    config.transport.oauth,
    saved.transport.type === "http" ? saved.transport.oauth : undefined,
  );
  assert.deepStrictEqual(config.transport.headers, [
    {
      name: "X-Token",
      value: "",
      sensitive: true,
      valueRedacted: true,
      storedAs: { server: "tracker", variable: "Authorization" },
    },
    { name: "X-Other", value: "", sensitive: true },
    { name: "X-New", value: "typed", sensitive: true },
  ]);
});
