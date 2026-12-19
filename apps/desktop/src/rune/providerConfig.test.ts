import { assert, it } from "@effect/vitest";
import {
  DEFAULT_SERVER_SETTINGS,
  ProviderDriverKind,
  ProviderInstanceId,
  SecretProviderId,
  type ManagedPolicySummary,
  type ProviderInstanceConfig,
} from "@t3tools/contracts";
import { describe, mutation } from "./providerConfig.ts";

const driver = ProviderDriverKind.make("claudeAgent");
const instanceId = ProviderInstanceId.make("claudeAgent_team");
const instance: ProviderInstanceConfig = {
  driver,
  enabled: false,
  config: { enabled: false, unknown: "keep", launchArgs: "--safe" },
  environment: [
    { name: "A", value: "private", sensitive: true },
    { name: "B", value: "", sensitive: false, valueRedacted: true },
    {
      name: "C",
      value: { provider: SecretProviderId.make("vault"), reference: "secret-path" },
      sensitive: true,
    },
    { name: "PUBLIC", value: "visible", sensitive: false },
  ],
};
const policy: ManagedPolicySummary = {
  organization: "Lab",
  lockedSettings: [],
  limits: {
    providers: { lockedInstanceFields: { [driver]: ["config.binaryPath", "environment.PUBLIC"] } },
  },
};
const config = {
  settings: { ...DEFAULT_SERVER_SETTINGS, providerInstances: { [instanceId]: instance } },
  providers: [],
  managedPolicy: policy,
};

it("keeps secret values and references out of the window while preserving them across unrelated changes", () => {
  const snapshot = describe(config, true, false, true);
  assert.deepEqual(
    snapshot.entries[0]?.variables.map((row) => [row.key, row.value, row.secret, row.locked]),
    [
      ["A", undefined, true, false],
      ["B", undefined, true, false],
      ["C", undefined, true, false],
      ["PUBLIC", "visible", false, true],
    ],
  );
  const enable = mutation(config, { type: "enabled", driver, instanceId, enabled: true });
  assert.deepEqual(enable, {
    operation: "upsert",
    instanceId,
    instance: {
      ...instance,
      enabled: true,
      config: { enabled: true, unknown: "keep", launchArgs: "--safe" },
    },
  });
  const path = mutation(config, {
    type: "field",
    instanceId,
    driver,
    key: "binaryPath",
    value: "other",
  });
  assert("error" in path);
  const variable = mutation(config, {
    type: "variable",
    instanceId,
    driver,
    key: "PUBLIC",
    value: null,
    sensitive: false,
  });
  assert("error" in variable);
  const stale = mutation(config, {
    type: "remove",
    instanceId,
    driver: ProviderDriverKind.make("codex"),
  });
  assert("error" in stale);
});

it("respects driver field validation, resolves colliding names and never launches a new instance on creation", () => {
  const create = mutation(config, { type: "create", driver, label: "Team" });
  assert.deepEqual(create, {
    operation: "create",
    instanceId: ProviderInstanceId.make("claudeAgent_team_2"),
    instance: { driver, displayName: "Team", enabled: false },
  });
  const invalid = mutation(config, {
    type: "field",
    driver,
    instanceId,
    key: "autoCompactWindow",
    value: "-1",
  });
  assert("error" in invalid);
  const valid = mutation(config, {
    type: "field",
    driver,
    instanceId,
    key: "autoCompactWindow",
    value: "300000",
  });
  assert.deepEqual(valid, {
    operation: "upsert",
    instanceId,
    instance: {
      ...instance,
      config: {
        enabled: false,
        unknown: "keep",
        launchArgs: "--safe",
        autoCompactWindow: "300000",
      },
    },
  });
});
