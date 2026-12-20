import { assert, it } from "@effect/vitest";
import { DEFAULT_SERVER_SETTINGS, ProjectId } from "@t3tools/contracts";
import { needsProjectFile, resolveDraftDefaults } from "./draftDefaults.ts";

const project = { id: ProjectId.make("app"), workspaceRoot: "/work/app" };
const environment = {
  settings: { ...DEFAULT_SERVER_SETTINGS, defaultRuntimeMode: "auto-accept-edits" as const },
};
const overridden = {
  settings: {
    ...environment.settings,
    projectSettingsOverrides: {
      [project.id]: {
        defaultRuntimeMode: "full-access" as const,
        defaultThreadEnvMode: "local" as const,
      },
    },
  },
};
const resolve = (
  config: Parameters<typeof resolveDraftDefaults>[0]["config"],
  projectFile: { defaultThreadEnvMode: "worktree" } | null = null,
  isGitRepo = true,
) => {
  const { runtimeMode, worktree } = resolveDraftDefaults({
    config,
    project,
    projectFile,
    projectHasThreads: true,
    isGitRepo,
  });
  return { runtimeMode, worktree };
};

// The native composer starts each new draft from what the web's new thread flow resolves.
it("resolves a new draft's defaults from the environment, project override and t3.json", () => {
  const worktreeFile = { defaultThreadEnvMode: "worktree" } as const;
  assert.deepStrictEqual(resolve(environment), {
    runtimeMode: "auto-accept-edits",
    worktree: false,
  });
  assert.deepStrictEqual(resolve(overridden), { runtimeMode: "full-access", worktree: false });
  assert.isTrue(needsProjectFile(environment, project));
  assert.isFalse(needsProjectFile(overridden, project));
  assert.deepStrictEqual(resolve(environment, worktreeFile).worktree, true);
  assert.deepStrictEqual(resolve(overridden, worktreeFile).worktree, false);
  assert.deepStrictEqual(resolve(environment, worktreeFile, false).worktree, false);
  assert.deepStrictEqual(
    resolve({
      ...overridden,
      managedPolicy: {
        organization: "Lab",
        lockedSettings: [],
        limits: { maxRuntimeMode: "auto-accept-edits" },
      },
    }).runtimeMode,
    "auto-accept-edits",
  );
});
