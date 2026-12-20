import { assert, it } from "@effect/vitest";
import { DEFAULT_SERVER_SETTINGS } from "@t3tools/contracts";
import { initializeGT } from "gt-i18n";
import { valuePatch } from "./preferences.ts";

await initializeGT({ defaultLocale: "en" });

const config = {
  settings: DEFAULT_SERVER_SETTINGS,
  managedPolicy: {
    organization: "Lab",
    lockedSettings: ["sourceControlWritingStyle"],
    limits: { maxRuntimeMode: "auto-accept-edits" as const },
  },
  environment: { capabilities: { repositoryIdentity: true } },
};

// The native panel writes the same patch the web does, and never one the server or policy refuses.
it("builds the web's patch for a value and refuses what policy or limits forbid", () => {
  assert.deepStrictEqual(valuePatch(config, "defaultRuntimeMode", "approval-required"), {
    defaultRuntimeMode: "approval-required",
  });
  assert.deepStrictEqual(valuePatch(config, "defaultRuntimeMode", "full-access"), {
    error: "Lab limits threads to Auto-accept edits.",
  });
  assert.deepStrictEqual(valuePatch(config, "worktreeSubmodules", ""), {
    worktreeSubmodules: null,
  });
  assert.deepStrictEqual(valuePatch(config, "branchNamePrefix", "  julius/ "), {
    branchNamePrefix: "julius/",
  });
  assert.deepStrictEqual(valuePatch(config, "sidebarAutoSettleAfterDays", "30"), {
    sidebarAutoSettleAfterDays: 30,
  });
  assert.deepStrictEqual(valuePatch(config, "sidebarAutoSettleAfterDays", ""), {
    sidebarAutoSettleAfterDays: null,
  });
  for (const days of ["0", "91", "2.5", "soon"])
    assert.property(valuePatch(config, "sidebarAutoSettleAfterDays", days), "error");
  assert.deepStrictEqual(valuePatch(config, "backgroundActivity", "battery-saver"), {
    backgroundActivity: { schemaVersion: 1, profile: "battery-saver", overrides: {} },
  });
  assert.property(valuePatch(config, "backgroundActivity", "advanced"), "error");
  assert.deepStrictEqual(valuePatch(config, "sourceControlWritingStyle.mode", "custom"), {
    error: "Managed by Lab.",
  });
  assert.property(valuePatch(config, "agentFeedback.mode", "auto"), "error");
  assert.deepStrictEqual(
    valuePatch(
      {
        ...config,
        environment: { capabilities: { repositoryIdentity: true, agentFeedback: true } },
      },
      "agentFeedback.mode",
      "auto",
    ),
    { agentFeedback: { mode: "auto" } },
  );
});
