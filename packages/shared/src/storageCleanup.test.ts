import { DEFAULT_SERVER_SETTINGS, ProjectId, type ServerSettings } from "@t3tools/contracts";
import { expect, it } from "vite-plus/test";
import { hasStorageCleanupRules } from "./storageCleanup.ts";

const projectId = ProjectId.make("project-a");
const withRules = (patch: Partial<ServerSettings>): ServerSettings => ({
  ...DEFAULT_SERVER_SETTINGS,
  ...patch,
});
const noRules = {
  worktreeKeepWhen: "uncommitted-changes",
  worktreeAfterDays: null,
  worktreeSettledAfterDays: null,
  worktreeOnMerge: false,
  worktreeOnDelete: false,
  worktreeUnchanged: false,
} as const;

// Gates "Delete now" on web and native: a project's own rules count, an environment turned off does not.
it("counts only rules a cleanup run would act on", () => {
  expect(hasStorageCleanupRules(DEFAULT_SERVER_SETTINGS)).toBe(false);
  expect(
    hasStorageCleanupRules(
      withRules({
        storageCleanup: { ...DEFAULT_SERVER_SETTINGS.storageCleanup, worktreeOnMerge: true },
        worktreeCleanup: { mode: "off" },
      }),
    ),
  ).toBe(false);
  expect(
    hasStorageCleanupRules(
      withRules({
        projectSettingsOverrides: {
          [projectId]: { worktreeCleanup: { mode: "custom", rules: noRules } },
        },
      }),
    ),
  ).toBe(false);
  expect(
    hasStorageCleanupRules(
      withRules({
        projectSettingsOverrides: {
          [projectId]: {
            worktreeCleanup: { mode: "custom", rules: { ...noRules, worktreeSettledAfterDays: 0 } },
          },
        },
      }),
    ),
  ).toBe(true);
  expect(
    hasStorageCleanupRules(
      withRules({
        storageCleanup: { ...DEFAULT_SERVER_SETTINGS.storageCleanup, logsAfterDays: 30 },
      }),
    ),
  ).toBe(true);
});
