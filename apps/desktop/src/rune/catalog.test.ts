import { assert, it } from "@effect/vitest";
import { ProviderDriverKind, ProviderInstanceId, type ServerProvider } from "@t3tools/contracts";
import { forSend, summarize } from "./catalog.ts";

it("matches the active workspace, hides non-invocable skills and sends only explicitly chosen modes", () => {
  const instanceId = ProviderInstanceId.make("my-agent");
  const modelSelection = { instanceId, model: "code" };
  const cwd = "/workspace/app";
  const checkedAt = "2026-01-01T00:00:00.000Z";
  const provider: ServerProvider = {
    instanceId,
    driver: ProviderDriverKind.make("claudeAgent"),
    enabled: true,
    installed: true,
    version: "1",
    status: "ready",
    auth: { status: "authenticated" },
    checkedAt,
    models: [],
    slashCommands: [{ name: "global" }],
    skills: [],
    workspaceSnapshots: [
      {
        cwd,
        checkedAt,
        models: [
          {
            slug: "code",
            name: "Local",
            isCustom: false,
            capabilities: {
              optionDescriptors: [
                {
                  id: "depth",
                  type: "select",
                  role: "reasoning",
                  label: "Reasoning",
                  promptInjectedValues: ["special"],
                  options: [
                    { id: "low", label: "Low", isDefault: true },
                    { id: "special", label: "Special" },
                  ],
                },
                {
                  id: "bypass",
                  type: "boolean",
                  role: "mode",
                  label: "Skip approval",
                  currentValue: true,
                },
                { id: "fastMode", type: "boolean", label: "Fast", currentValue: true },
              ],
            },
          },
        ],
        slashCommands: [{ name: "compact" }, { name: "check" }],
        skills: [
          { name: "check", enabled: true, path: "/repo/check/SKILL.md" },
          { name: "private", enabled: true, userInvocable: false, path: "/repo/private/SKILL.md" },
          { name: "off", enabled: false, path: "/repo/off/SKILL.md" },
        ],
      },
    ],
  };
  const menu = summarize([provider], { action: "catalog", cwd, modelSelection });
  assert.deepEqual(
    menu.commands.map((item) => item.insert),
    ["/compact", "$check"],
  );
  assert.deepEqual(
    menu.models[instanceId]?.map((m) => m.name),
    ["Local"],
  );
  assert.deepEqual(
    menu.traits
      .filter((trait) => trait.reasoning)
      .flatMap((trait) => trait.choices.map((choice) => choice.id)),
    ["low"],
  );
  assert.equal(menu.traits.find((trait) => trait.id === "fastMode")?.value, false);
  assert.deepEqual(forSend([provider], modelSelection, cwd).options, [
    { id: "fastMode", value: false },
  ]);
  const explicit = {
    ...modelSelection,
    options: [
      { id: "fastMode", value: true },
      { id: "bypass", value: false },
    ],
  };
  assert.deepEqual(forSend([provider], explicit, cwd), explicit);
  assert.deepEqual(
    summarize([provider], { action: "catalog", cwd: "/other", modelSelection }).commands.map(
      (item) => item.insert,
    ),
    ["/global"],
  );
  assert.deepEqual(forSend([provider], modelSelection, "/other"), modelSelection);
});
