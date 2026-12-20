import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import {
  ProjectId,
  ProjectScriptIcon,
  type ServerSettings,
  T3_PROJECT_FILE_NAME,
  T3ProjectFileScript,
  ThreadId,
  TrimmedNonEmptyString,
  WS_METHODS,
} from "@t3tools/contracts";
import { findReusableProjectScriptTerminal } from "@t3tools/shared/projectScriptTerminal";
import {
  buildProjectScript,
  importableFileScripts,
  nextProjectScriptId,
  primaryProjectScript,
  projectScriptCwd,
  projectScriptIdsInEnvironment,
  projectScriptInput,
  projectScriptInputFromFile,
  projectScriptRuntimeEnv,
  projectScriptsSettingsPatch,
  projectScriptTerminalInput,
  releaseClaimedRoles,
  resolveProjectScripts,
  type ProjectScriptInput,
} from "@t3tools/shared/projectScripts";
import { projectScriptMenuLabel } from "@t3tools/shared/projectScriptsCopy";
import { parseT3ProjectFile } from "@t3tools/shared/t3ProjectFile";
import { nextTerminalId } from "@t3tools/shared/terminalLabels";
import * as SecureRandom from "effect/crypto/SecureRandom";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";
import type * as Terminal from "./terminal.ts";

const Request = Schema.Union([
  Schema.Struct({
    type: Schema.Literal("run"),
    projectId: ProjectId,
    threadId: ThreadId,
    worktreePath: Schema.NullOr(TrimmedNonEmptyString),
    scriptId: TrimmedNonEmptyString,
    panes: Schema.Array(Schema.String),
    active: Schema.NullOr(Schema.String),
  }),
  Schema.Struct({ type: Schema.Literal("file"), projectId: ProjectId, cwd: TrimmedNonEmptyString }),
  Schema.Struct({
    type: Schema.Literal("import"),
    projectId: ProjectId,
    script: T3ProjectFileScript,
  }),
  Schema.Struct({
    type: Schema.Literal("save"),
    projectId: ProjectId,
    scriptId: Schema.NullOr(TrimmedNonEmptyString),
    fields: Schema.Struct({
      name: TrimmedNonEmptyString,
      command: TrimmedNonEmptyString,
      icon: ProjectScriptIcon,
      runOnWorktreeCreate: Schema.Boolean,
    }),
  }),
  Schema.Struct({
    type: Schema.Literal("delete"),
    projectId: ProjectId,
    scriptId: TrimmedNonEmptyString,
  }),
]);
export const Command = Schema.Struct({
  action: Schema.Literal("projectScripts"),
  request: Request,
});
type Request = typeof Request.Type;

const SCRIPT_TERMINAL = { cols: 120, rows: 30 };
const missing = "This action changed or was removed. Open the project actions again.";

export function make(
  { environmentId, registry, server, shells, terminal, terminalAccess }: Clients,
  terminals: ReturnType<typeof Terminal.make>,
) {
  const settingsAtom = server.settingsValueAtom(environmentId);
  const shellState = shells.stateValueAtom(environmentId);
  const writable = server.updateSettings.permissionAtom(environmentId, {
    patch: { defaultProjectScripts: [] },
  });
  const view = Atom.make((get) => {
    const settings = get(settingsAtom);
    const snapshot = Option.getOrNull(get(shellState).snapshot);
    if (!settings || !snapshot) return null;
    return {
      type: "projectScripts",
      writable: get(writable),
      projects: snapshot.projects.map((project) => {
        const scripts = resolveProjectScripts(settings, project);
        return {
          id: project.id,
          primary: primaryProjectScript(scripts)?.id ?? null,
          scripts: scripts.map((script) => ({
            id: script.id,
            name: script.name,
            label: projectScriptMenuLabel(script),
            command: script.command,
            icon: script.icon,
            runOnWorktreeCreate: script.runOnWorktreeCreate,
          })),
        };
      }),
    };
  });
  const observe = AtomRegistry.toStream(registry, view).pipe(
    Stream.filter((value) => value !== null),
    Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
  );

  // The config stream can lag the reply to a save, and the next save must start from that reply.
  let acknowledged: { streamed: ServerSettings | null; settings: ServerSettings } | null = null;
  const latest = () => {
    const streamed = registry.get(settingsAtom);
    if (acknowledged?.streamed === streamed) return acknowledged.settings;
    return streamed;
  };
  const projectsNow = () => Option.getOrNull(registry.get(shellState).snapshot)?.projects ?? [];

  const persist = Effect.fn("Armada.projectScripts.persist")(function* (
    projectId: ProjectId,
    change: (
      scripts: ReturnType<typeof resolveProjectScripts>,
      settings: ServerSettings,
    ) => ReturnType<typeof resolveProjectScripts> | null,
  ) {
    if (!registry.get(writable)) return { error: "This connection cannot change project actions." };
    const settings = latest();
    const project = projectsNow().find((p) => p.id === projectId);
    if (!settings || !project) return { error: "Reconnect to change project actions." };
    const next = change(resolveProjectScripts(settings, project), settings);
    if (next === null) return { error: missing };
    const overrides = registry.get(server.configValueAtom(environmentId))?.environment.capabilities
      .projectSettingsOverrides;
    const streamed = registry.get(settingsAtom);
    const saved = yield* server.updateSettings.run(registry, {
      environmentId,
      input: { patch: projectScriptsSettingsPatch(settings, projectId, next, overrides === true) },
    });
    acknowledged = { streamed, settings: saved };
    return { saved: true };
  });

  const add = (projectId: ProjectId, input: ProjectScriptInput) =>
    persist(projectId, (scripts, settings) => {
      const id = nextProjectScriptId(input.name, [
        ...scripts.map((script) => script.id),
        ...projectScriptIdsInEnvironment(settings, projectsNow()),
      ]);
      return [
        ...scripts.map((script) => releaseClaimedRoles(script, input)),
        buildProjectScript(id, input),
      ];
    });

  const perform = Effect.fn("Armada.projectScripts.perform")(function* (request: Request) {
    switch (request.type) {
      case "run": {
        if (registry.get(terminalAccess) !== "operate")
          return { error: "This connection cannot run commands in terminals." };
        const settings = latest();
        const project = projectsNow().find((p) => p.id === request.projectId);
        const script =
          settings && project
            ? resolveProjectScripts(settings, project).find((s) => s.id === request.scriptId)
            : undefined;
        if (!project || !script) return { error: missing };
        const listed = registry.get(terminal.metadata({ environmentId, input: null }));
        const sessions = AsyncResult.isSuccess(listed)
          ? listed.value.filter((t) => t.threadId === request.threadId)
          : null;
        const known = [
          ...new Set([...request.panes, ...(sessions ?? []).map((t) => t.terminalId)]),
        ];
        const reused =
          script.stopOnSettle || sessions === null
            ? null
            : findReusableProjectScriptTerminal({
                drawerTerminalIds: known,
                activeTerminalId: request.active ?? "",
                panelTerminalIds: new Set(),
                runningTerminalIds: sessions
                  .filter((t) => t.hasRunningSubprocess)
                  .map((t) => t.terminalId),
                closingTerminalIds: [],
              });
        const suffix =
          sessions === null
            ? yield* (yield* SecureRandom.SecureRandom).uuidV4().pipe(Effect.orDie)
            : undefined;
        const terminalId = reused ?? nextTerminalId(known, suffix);
        const location = {
          project: { cwd: project.workspaceRoot },
          worktreePath: request.worktreePath,
        };
        yield* terminal.open.run(registry, {
          environmentId,
          input: {
            threadId: request.threadId,
            terminalId,
            cwd: projectScriptCwd(location),
            ...(request.worktreePath !== null ? { worktreePath: request.worktreePath } : {}),
            env: projectScriptRuntimeEnv(location),
            stopOnSettle: script.stopOnSettle ?? false,
            ...(reused === null ? SCRIPT_TERMINAL : {}),
          },
        });
        yield* terminals.write({
          threadId: request.threadId,
          terminalId,
          data: projectScriptTerminalInput(script.command),
        });
        return { terminalId };
      }
      case "file": {
        const file = yield* runEnvironmentRpcCommand(environmentId, WS_METHODS.projectsReadFile, {
          cwd: request.cwd,
          relativePath: T3_PROJECT_FILE_NAME,
          allowMissing: true,
        });
        if (file.exists === false || file.truncated) return { file: [] };
        const parsed = parseT3ProjectFile(file.contents);
        if (!parsed) return { file: [], invalid: true };
        const settings = latest();
        const project = projectsNow().find((p) => p.id === request.projectId);
        const scripts = settings && project ? resolveProjectScripts(settings, project) : [];
        return { file: importableFileScripts(scripts, parsed.scripts ?? []) };
      }
      case "import":
        return yield* add(request.projectId, projectScriptInputFromFile(request.script));
      case "save": {
        const { scriptId, fields } = request;
        if (scriptId === null)
          return yield* add(request.projectId, {
            ...fields,
            waitForSetup: false,
            runOnSettle: false,
            previewUrl: null,
            autoOpenPreview: false,
          });
        return yield* persist(request.projectId, (scripts) => {
          const current = scripts.find((script) => script.id === scriptId);
          if (!current) return null;
          const input = { ...projectScriptInput(current), ...fields };
          return scripts.map((script) =>
            script.id === scriptId
              ? buildProjectScript(scriptId, input)
              : releaseClaimedRoles(script, input),
          );
        });
      }
      case "delete":
        return yield* persist(request.projectId, (scripts) =>
          scripts.some((script) => script.id === request.scriptId)
            ? scripts.filter((script) => script.id !== request.scriptId)
            : null,
        );
    }
  });

  const handle = (id: number, request: Request) =>
    Stream.fromEffect(
      perform(request).pipe(
        Effect.catch((cause) =>
          Effect.succeed({
            error:
              thrownErrorMessage(cause) ??
              (request.type === "run" ? "Could not run this action." : "Could not save actions."),
          }),
        ),
        Effect.map((result) => ({ type: "projectScript", id, ...result })),
      ),
    );
  return { observe, handle };
}
