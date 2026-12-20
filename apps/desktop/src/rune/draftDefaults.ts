import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import {
  clampManagedRuntimeMode,
  type OrchestrationV2ShellSnapshot,
  type ProjectId,
  type ServerConfig,
  type T3ProjectFile,
  WS_METHODS,
} from "@t3tools/contracts";
import {
  type LegacyProjectSettingsFields,
  resolveNewThreadEnvMode,
  resolveProjectSettings,
  resolveSendEnvMode,
} from "@t3tools/shared/projectSettings";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Stream from "effect/Stream";
import { Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";
import { readT3ProjectFile } from "./projectFile.ts";

type Config = Pick<ServerConfig, "settings" | "managedPolicy" | "newProjectsRoot">;
type Project = Pick<OrchestrationV2ShellSnapshot["projects"][number], "id" | "workspaceRoot"> &
  LegacyProjectSettingsFields;

/** As the web: t3.json only matters when neither the environment nor the project chose a workspace. */
export const needsProjectFile = (config: Config, project: Project) =>
  resolveProjectSettings(config.settings, project.id, project).settings.defaultThreadEnvMode ===
  null;

/** What a new draft in `project` starts with, resolved as the web's new thread flow does. */
export function resolveDraftDefaults(input: {
  readonly config: Config;
  readonly project: Project;
  readonly projectFile: T3ProjectFile | null;
  readonly projectHasThreads: boolean;
  readonly isGitRepo: boolean;
}) {
  const { config, project } = input;
  const projectSettings = resolveProjectSettings(
    config.settings,
    project.id,
    project,
    input.projectFile,
  );
  const requestedEnvMode = resolveNewThreadEnvMode({
    projectSettings,
    workspaceRoot: project.workspaceRoot,
    newProjectsRoot: config.newProjectsRoot,
    projectHasThreads: input.projectHasThreads,
  });
  const mode = projectSettings.settings.defaultRuntimeMode;
  return {
    type: "draftDefaults",
    projectId: project.id,
    runtimeMode: clampManagedRuntimeMode(config.managedPolicy, mode) ?? mode,
    worktree: resolveSendEnvMode({ requestedEnvMode, isGitRepo: input.isGitRepo }) === "worktree",
    modelSelection: projectSettings.settings.defaultModelSelection,
  };
}

export function make(
  { environmentId, registry, server, shells }: Clients,
  projectHasThreads: (projectId: ProjectId) => Atom.Atom<boolean>,
) {
  const config = server.configValueAtom(environmentId);
  const shellState = shells.stateValueAtom(environmentId);
  return (projectId: ProjectId) => {
    const hasThreads = projectHasThreads(projectId);
    const inputs = Atom.make((get) => {
      const current = get(config);
      const project = Option.getOrNull(get(shellState).snapshot)?.projects.find(
        (candidate) => candidate.id === projectId,
      );
      return current === null || project === undefined
        ? null
        : { config: current, project, hasThreads: get(hasThreads) };
    });
    // Read once per selection, so settings pushes and shell events never read the disk again.
    let root: string | undefined;
    let projectFile: T3ProjectFile | null | undefined;
    let isGitRepo: boolean | undefined;
    return AtomRegistry.toStream(registry, inputs).pipe(
      Stream.filter((input) => input !== null),
      Stream.changesWith(
        (a, b) => a.config === b.config && a.project === b.project && a.hasThreads === b.hasThreads,
      ),
      Stream.mapEffect(
        Effect.fn("Armada.draftDefaults.resolve")(function* ({ config, project, hasThreads }) {
          if (project.workspaceRoot !== root) {
            root = project.workspaceRoot;
            projectFile = undefined;
            isGitRepo = undefined;
          }
          if (projectFile === undefined && needsProjectFile(config, project)) {
            projectFile = (yield* readT3ProjectFile(environmentId, project.workspaceRoot)) ?? null;
          }
          const resolve = (repo: boolean) =>
            resolveDraftDefaults({
              config,
              project,
              projectFile: projectFile ?? null,
              projectHasThreads: hasThreads,
              isGitRepo: repo,
            });
          const defaults = resolve(isGitRepo ?? true);
          if (!defaults.worktree || isGitRepo !== undefined) return defaults;
          // An unknown checkout counts as a repository, as in the web.
          isGitRepo = yield* runEnvironmentRpcCommand(environmentId, WS_METHODS.vcsListRefs, {
            cwd: project.workspaceRoot,
            limit: 1,
          }).pipe(
            Effect.map((refs) => refs.isRepo),
            Effect.orElseSucceed(() => true),
          );
          return resolve(isGitRepo);
        }),
      ),
      Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
    );
  };
}
