import { assert, it } from "@effect/vitest";
import {
  DEFAULT_SERVER_SETTINGS,
  ProjectId,
  ProviderDriverKind,
  ProviderInstanceId,
  type ServerProvider,
  type ServerProviderModel,
} from "@t3tools/contracts";
import { initializeGT } from "gt-i18n";
import { environmentModelPatch, projectPatch, projectRows, valuePatch } from "./preferences.ts";

await initializeGT({ defaultLocale: "en" });

const config = {
  settings: DEFAULT_SERVER_SETTINGS,
  managedPolicy: {
    organization: "Lab",
    lockedSettings: ["sourceControlWritingStyle"],
    limits: { maxRuntimeMode: "auto-accept-edits" as const },
  },
  environment: { capabilities: { repositoryIdentity: true } },
  providers: [],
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

// A project row writes only that project's override, and its way back clears only that override.
it("writes and clears project overrides as the web does, refusing stale or locked rows", () => {
  const project = ProjectId.make("project");
  const style = {
    ...DEFAULT_SERVER_SETTINGS.sourceControlWritingStyle,
    mode: "custom" as const,
    customInstructions: "Short.",
  };
  const scoped = {
    ...config,
    settings: {
      ...DEFAULT_SERVER_SETTINGS,
      projectSettingsOverrides: {
        [project]: { branchNamePrefix: "julius/", sourceControlWritingStyle: style },
      },
    },
    environment: { capabilities: { repositoryIdentity: true, projectSettingsOverrides: true } },
  };
  const unlocked = { settings: scoped.settings, environment: scoped.environment, providers: [] };
  const overrides = scoped.settings.projectSettingsOverrides[project];

  assert.deepStrictEqual(
    projectPatch(scoped, project, null, {
      type: "set",
      key: "defaultRuntimeMode",
      value: "approval-required",
      previous: "full-access",
    }),
    {
      projectSettingsOverrides: {
        [project]: { ...overrides, defaultRuntimeMode: "approval-required" },
      },
    },
  );
  assert.deepStrictEqual(
    projectPatch(scoped, project, null, {
      type: "toggle",
      key: "enableAgentBrowserAccess",
      previous: true,
    }),
    { projectSettingsOverrides: { [project]: { ...overrides, enableAgentBrowserAccess: false } } },
  );
  assert.deepStrictEqual(
    projectPatch(scoped, project, null, {
      type: "clear",
      key: "branchNamePrefix",
      previous: "julius/",
      projectId: project,
    }),
    {
      projectSettingsOverrides: {
        [project]: { sourceControlWritingStyle: style },
      },
    },
  );
  // The mode row resets the mode and keeps the project's own instructions.
  assert.deepStrictEqual(
    projectPatch(unlocked, project, null, {
      type: "clear",
      key: "sourceControlWritingStyle.mode",
      previous: "custom",
      projectId: project,
    }),
    {
      projectSettingsOverrides: {
        [project]: {
          branchNamePrefix: "julius/",
          sourceControlWritingStyle: {
            ...DEFAULT_SERVER_SETTINGS.sourceControlWritingStyle,
            customInstructions: "Short.",
          },
        },
      },
    },
  );
  assert.deepStrictEqual(
    projectPatch(scoped, project, null, {
      type: "set",
      key: "sourceControlWritingStyle.customInstructions",
      value: "Plain.",
      previous: "Short.",
    }),
    { error: "Managed by Lab." },
  );
  assert.deepStrictEqual(
    projectPatch(scoped, project, null, {
      type: "set",
      key: "branchNamePrefix",
      value: "t3/",
      previous: "",
    }),
    { error: "This setting changed. Review its current value." },
  );
  assert.deepStrictEqual(
    projectPatch(scoped, project, null, {
      type: "set",
      key: "defaultRuntimeMode",
      value: "full-access",
      previous: "full-access",
    }),
    { error: "Lab limits threads to Auto-accept edits." },
  );
  assert.deepStrictEqual(
    projectPatch(scoped, project, null, {
      type: "toggle",
      key: "keepAwakeWhileAgentsWork",
      previous: false,
    }),
    { error: "This setting is environment-wide and cannot be overridden by a project." },
  );
  assert.deepStrictEqual(
    projectPatch({ ...scoped, environment: config.environment }, project, null, {
      type: "set",
      key: "defaultRuntimeMode",
      value: "auto",
      previous: "full-access",
    }),
    { error: "Update this environment's server to set project overrides." },
  );

  // A t3.json value shows as inherited and stays editable; an override then wins over the file.
  const file = { defaultThreadEnvMode: "worktree" as const };
  const workspace = projectRows(scoped, project, file, true).rows.find(
    (row) => row.key === "defaultThreadEnvMode",
  );
  assert.deepStrictEqual(workspace && [workspace.source, workspace.overridden, workspace.control], [
    "Inherited from the repository's t3.json",
    false,
    {
      kind: "choice",
      value: "worktree",
      options: [
        { value: "local", label: "Current checkout", disabled: false },
        { value: "worktree", label: "New worktree", disabled: false },
      ],
    },
  ]);
  assert.deepStrictEqual(
    projectPatch(scoped, project, file, {
      type: "set",
      key: "defaultThreadEnvMode",
      value: "local",
      previous: "worktree",
    }),
    { projectSettingsOverrides: { [project]: { ...overrides, defaultThreadEnvMode: "local" } } },
  );
  assert.deepStrictEqual(
    projectPatch(scoped, project, file, {
      type: "set",
      key: "defaultThreadEnvMode",
      value: "",
      previous: "worktree",
    }),
    { error: "Choose one of the listed options." },
  );
  assert.deepStrictEqual(
    projectPatch(scoped, project, file, {
      type: "clear",
      key: "defaultThreadEnvMode",
      previous: "worktree",
      projectId: project,
    }),
    { error: "This setting changed. Review its current value." },
  );
  // Dependent rows follow the project's value: its custom style shows its instructions row.
  const keys = projectRows(unlocked, project, null, true).rows.map((row) => row.key);
  assert.include(keys, "sourceControlWritingStyle.customInstructions");
  assert.notInclude(keys, "keepAwakeWhileAgentsWork");
});

// Model rows accept only what the environment's own snapshot offers for that setting.
it("writes model settings in both scopes and refuses models the setting does not offer", () => {
  const project = ProjectId.make("project");
  const codex = ProviderInstanceId.make("codex");
  const claude = ProviderInstanceId.make("claudeAgent");
  const provider = (
    instanceId: ProviderInstanceId,
    displayName: string,
    models: ReadonlyArray<Pick<ServerProviderModel, "slug" | "name" | "supportsTextGeneration">>,
    investigatesCheckout = true,
  ): ServerProvider => ({
    instanceId,
    driver: ProviderDriverKind.make(instanceId),
    displayName,
    enabled: true,
    installed: true,
    version: "1",
    status: "ready",
    auth: { status: "authenticated" },
    checkedAt: "2026-01-01T00:00:00.000Z",
    models: models.map((model) => ({ ...model, isCustom: false, capabilities: null })),
    slashCommands: [],
    skills: [],
    investigatesCheckout,
  });
  const high = { instanceId: codex, model: "gpt-5", options: [{ id: "effort", value: "high" }] };
  const overrides = {
    reviewGuideModelSelection: { instanceId: codex, model: "gpt-5" },
    providerInstances: { [claude]: { enabled: false } },
  };
  const unlocked = {
    settings: {
      ...DEFAULT_SERVER_SETTINGS,
      sourceControlWriterModelSelection: high,
      reviewGuidesEnabled: true,
      projectSettingsOverrides: { [project]: overrides },
    },
    environment: { capabilities: { repositoryIdentity: true, projectSettingsOverrides: true } },
    providers: [
      provider(codex, "Codex", [
        { slug: "gpt-5", name: "GPT-5" },
        { slug: "gpt-image", name: "Image", supportsTextGeneration: false },
      ]),
      provider(claude, "Claude", [{ slug: "opus", name: "Opus" }], false),
    ],
  };
  const models = {
    ...unlocked,
    managedPolicy: { organization: "Lab", lockedSettings: ["defaultModelSelection"] },
  };
  const writer = JSON.stringify([codex, "gpt-5"]);

  assert.deepStrictEqual(
    environmentModelPatch(unlocked, {
      type: "model",
      key: "defaultModelSelection",
      selection: { instanceId: claude, model: "opus" },
      previous: "",
    }),
    { defaultModelSelection: { instanceId: claude, model: "opus" } },
  );
  // A new model starts without the old model's options, as in the web.
  assert.deepStrictEqual(
    environmentModelPatch(models, {
      type: "model",
      key: "sourceControlWriterModelSelection",
      selection: { instanceId: claude, model: "opus" },
      previous: writer,
    }),
    { sourceControlWriterModelSelection: { instanceId: claude, model: "opus" } },
  );
  assert.deepStrictEqual(
    environmentModelPatch(models, {
      type: "model",
      key: "sourceControlWriterModelSelection",
      previous: writer,
    }),
    { sourceControlWriterModelSelection: null },
  );
  const refused = { error: "Choose one of the listed models." };
  const textModel = JSON.stringify([
    codex,
    DEFAULT_SERVER_SETTINGS.textGenerationModelSelection.model,
  ]);
  for (const [key, selection, previous] of [
    ["textGenerationModelSelection", { instanceId: codex, model: "gpt-image" }, textModel],
    ["textGenerationModelSelection", undefined, textModel],
    ["textGenerationModelSelection", { instanceId: "nope", model: "gpt-5" }, textModel],
    ["reviewGuideModelSelection", { instanceId: claude, model: "opus" }, ""],
  ] as const)
    assert.deepStrictEqual(
      environmentModelPatch(models, {
        type: "model",
        key,
        previous,
        ...(selection ? { selection } : {}),
      }),
      refused,
    );
  assert.deepStrictEqual(
    environmentModelPatch(models, {
      type: "model",
      key: "sourceControlWriterModelSelection",
      selection: { instanceId: codex, model: "gpt-5" },
      previous: "",
    }),
    { error: "This setting changed. Review its current value." },
  );
  assert.deepStrictEqual(
    environmentModelPatch(models, {
      type: "model",
      key: "defaultModelSelection",
      selection: { instanceId: codex, model: "gpt-5" },
      previous: "",
    }),
    { error: "Managed by Lab." },
  );

  // In a project, the row shows the project's value and offers only what the project can use.
  const review = projectRows(unlocked, project, null, true).rows.find(
    (row) => row.key === "reviewGuideModelSelection",
  );
  assert.deepStrictEqual(review && [review.source, review.control], [
    "Overridden for this project",
    {
      kind: "model",
      value: writer,
      selection: { instanceId: codex, model: "gpt-5" },
      label: "Codex · GPT-5",
      unset: "Use writer model",
      accepts: [{ id: codex, skip: ["gpt-image"] }],
    },
  ]);
  assert.deepStrictEqual(
    projectPatch(unlocked, project, null, {
      type: "model",
      key: "defaultModelSelection",
      selection: { instanceId: codex, model: "gpt-5" },
      previous: "",
    }),
    {
      projectSettingsOverrides: {
        [project]: { ...overrides, defaultModelSelection: { instanceId: codex, model: "gpt-5" } },
      },
    },
  );
  assert.deepStrictEqual(
    projectPatch(unlocked, project, null, {
      type: "model",
      key: "defaultModelSelection",
      selection: { instanceId: claude, model: "opus" },
      previous: "",
    }),
    refused,
  );
  assert.deepStrictEqual(
    projectPatch(unlocked, project, null, {
      type: "model",
      key: "sourceControlWriterModelSelection",
      previous: writer,
    }),
    {
      projectSettingsOverrides: {
        [project]: { ...overrides, sourceControlWriterModelSelection: null },
      },
    },
  );
  assert.deepStrictEqual(
    projectPatch(unlocked, project, null, {
      type: "clear",
      key: "reviewGuideModelSelection",
      previous: writer,
      projectId: project,
    }),
    { projectSettingsOverrides: { [project]: { providerInstances: overrides.providerInstances } } },
  );
  assert.deepStrictEqual(
    projectPatch(models, project, null, {
      type: "model",
      key: "defaultModelSelection",
      selection: { instanceId: codex, model: "gpt-5" },
      previous: "",
    }),
    { error: "Managed by Lab." },
  );
});
