import { assert, it } from "@effect/vitest";
import { DEFAULT_SERVER_SETTINGS, ProjectId, type ServerSettings } from "@t3tools/contracts";
import { resolveWorktreeCleanup } from "@t3tools/shared/projectSettings";
import { applyServerSettingsPatch } from "@t3tools/shared/serverSettings";
import { modePatch, settingsPatch } from "./storageSettings.ts";

const projectId = ProjectId.make("project-a");

// A rule saved in the wrong scope deletes worktrees the user meant to keep.
it("keeps a project's own cleanup rules apart from the environment's", () => {
  let settings: ServerSettings = {
    ...DEFAULT_SERVER_SETTINGS,
    storageCleanup: { ...DEFAULT_SERVER_SETTINGS.storageCleanup, worktreeOnDelete: true },
    projectSettingsOverrides: { [projectId]: { pullRequestMergeMethod: "squash" } },
  };
  const environment = resolveWorktreeCleanup(settings, null);
  const apply = (patch: Parameters<typeof applyServerSettingsPatch>[1]) => {
    settings = applyServerSettingsPatch(settings, patch);
  };

  apply(modePatch(settings, projectId, "custom"));
  apply(settingsPatch(settings, projectId, { key: "worktreeSettledAfterDays", value: -3 }));
  apply(settingsPatch(settings, projectId, { key: "worktreeAfterDays", value: 0 }));
  assert.deepStrictEqual(resolveWorktreeCleanup(settings, projectId), {
    ...environment,
    worktreeSettledAfterDays: 0,
    worktreeAfterDays: 1,
  });
  assert.deepStrictEqual(resolveWorktreeCleanup(settings, null), environment);

  apply(modePatch(settings, projectId, "off"));
  assert.isFalse(resolveWorktreeCleanup(settings, projectId).worktreeOnDelete);

  apply(modePatch(settings, projectId, "inherit"));
  assert.deepStrictEqual(resolveWorktreeCleanup(settings, projectId), environment);
  assert.deepStrictEqual(settings.projectSettingsOverrides[projectId], {
    pullRequestMergeMethod: "squash",
  });

  apply(settingsPatch(settings, null, { key: "worktreeAfterDays", value: 9999 }));
  assert.strictEqual(resolveWorktreeCleanup(settings, projectId).worktreeAfterDays, 3650);
});
