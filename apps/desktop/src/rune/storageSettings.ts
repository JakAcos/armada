import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  isManagedSettingPath,
  ProjectId,
  type ServerConfig,
  type ServerSettings,
  type ServerSettingsPatch,
  shouldRecommendDatabaseCompaction,
  type StorageCleanupReport,
  type StorageCleanupSettings,
  WorktreeKeepWhen,
} from "@t3tools/contracts";
import { formatBytes } from "@t3tools/shared/formatBytes";
import {
  clearProjectSettingsOverrides,
  resolveProjectSettings,
  resolveWorktreeCleanup,
} from "@t3tools/shared/projectSettings";
import {
  clampRetentionDays,
  customWorktreeCleanup,
  environmentWorktreeCleanupPatch,
  hasStorageCleanupRules,
  storageCleanupEntryFolder,
  storageCleanupEntrySize,
  worktreeCleanupMode,
} from "@t3tools/shared/storageCleanup";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";

const Change = Schema.Union([
  Schema.Struct({
    key: Schema.Literals(["worktreeOnDelete", "worktreeOnMerge", "worktreeUnchanged"]),
    value: Schema.Boolean,
  }),
  Schema.Struct({
    key: Schema.Literals([
      "worktreeAfterDays",
      "worktreeSettledAfterDays",
      "browserArtifactsAfterDays",
      "logsAfterDays",
    ]),
    value: Schema.NullOr(Schema.Finite),
  }),
  Schema.Struct({ key: Schema.Literal("worktreeKeepWhen"), value: WorktreeKeepWhen }),
]);
type Change = typeof Change.Type;
const Mode = Schema.Literals(["inherit", "off", "custom"]);

const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("observe"), projectId: Schema.optionalKey(ProjectId) }),
  Schema.Struct({
    type: Schema.Literal("set"),
    projectId: Schema.optionalKey(ProjectId),
    change: Change,
  }),
  Schema.Struct({ type: Schema.Literal("mode"), projectId: ProjectId, mode: Mode }),
  Schema.Struct({ type: Schema.Literal("run") }),
]);
type Request = typeof Request.Type;
export const Command = Schema.Struct({
  action: Schema.Literal("storageSettings"),
  request: Request,
});

const UPDATE_SERVER = "Update this environment's server to use storage cleanup.";
const UPDATE_SERVER_PROJECT =
  "Update this environment's server to configure project worktree cleanup.";
const NO_WRITE = "This connection lacks permission to change settings on the selected environment.";
const RECONNECT = "Reconnect the selected environment to change this setting.";

const RULES = {
  worktreeOnDelete: {
    title: "Delete worktrees with deleted threads",
    description:
      "Remove unused worktrees when active or archived threads are deleted. Worktrees with local changes are kept.",
  },
  worktreeOnMerge: {
    title: "Delete merged worktrees",
    description:
      "Remove worktrees whose pull request is merged and whose commits are included in the default branch.",
  },
  worktreeAfterDays: {
    title: "Delete inactive worktrees",
    description:
      "Remove worktrees after their threads have been inactive for this many days. Branches and thread history are kept.",
  },
  worktreeSettledAfterDays: {
    title: "Delete settled worktrees",
    description:
      "Remove worktrees this many days after their thread settles. Set 0 days to remove them at the next cleanup. Branches and thread history are kept.",
  },
  worktreeUnchanged: {
    title: "Delete unchanged worktrees",
    description: "Remove worktrees with no commits beyond the default branch.",
  },
  worktreeKeepWhen: { title: "Keep worktrees with local changes", description: "" },
  browserArtifactsAfterDays: {
    title: "Delete old browser artifacts",
    description:
      "Delete saved browser captures after this many days. Older capture links will no longer open.",
  },
  logsAfterDays: {
    title: "Delete old rotated logs",
    description: "Delete inactive rotated log files after this many days. Current logs are kept.",
  },
} as const satisfies Record<Change["key"], { title: string; description: string }>;

const KEEP_WHEN = [
  {
    value: "any-local-files",
    label: "Any local files",
    description: "Includes ignored files, except node_modules.",
  },
  {
    value: "uncommitted-changes",
    label: "Uncommitted changes",
    description: "Keeps edits and untracked files. Deletes ignored files, including .env.",
  },
  {
    value: "tracked-changes",
    label: "Edited tracked files",
    description: "Deletes untracked and ignored files, including .env.",
  },
] as const;

const MODE_NOTES = {
  inherit: "Use this environment's worktree cleanup rules.",
  off: "Keep this project's worktrees until you delete them manually.",
  custom: "Use these rules for this project.",
} as const;

function lockedBy(config: ServerConfig, paths: ReadonlyArray<string>) {
  const policy = config.managedPolicy;
  return policy && paths.some((path) => isManagedSettingPath(policy, path))
    ? `Managed by ${policy.organization}.`
    : null;
}

const lockPaths = (key: Change["key"], projectId: ProjectId | null) =>
  key === "browserArtifactsAfterDays" || key === "logsAfterDays"
    ? [`storageCleanup.${key}`]
    : projectId === null
      ? ["worktreeCleanup", `storageCleanup.${key}`]
      : ["worktreeCleanup"];

function row(
  config: ServerConfig,
  projectId: ProjectId | null,
  key: Change["key"],
  value: unknown,
) {
  const locked = lockedBy(config, lockPaths(key, projectId));
  const { title, description } = RULES[key];
  if (key === "worktreeKeepWhen") {
    const choice = KEEP_WHEN.find((option) => option.value === value) ?? KEEP_WHEN[1];
    return {
      key,
      title,
      description: choice.description,
      locked,
      control: {
        kind: "choice",
        value: choice.value,
        options: KEEP_WHEN.map(({ value, label }) => ({ value, label })),
      },
    };
  }
  return {
    key,
    title,
    description,
    locked,
    control:
      typeof value === "boolean"
        ? { kind: "switch", on: value }
        : { kind: "days", days: typeof value === "number" ? value : null },
  };
}

/** The worktree rules shown in one scope, split as the web splits them around its Advanced fold. */
function worktreeRows(config: ServerConfig, projectId: ProjectId | null) {
  const rules = resolveWorktreeCleanup(config.settings, projectId);
  const capabilities = config.environment.capabilities;
  const rule = (key: keyof typeof rules) => row(config, projectId, key, rules[key]);
  return {
    rules: [rule("worktreeOnDelete"), rule("worktreeOnMerge"), rule("worktreeAfterDays")],
    advanced: [
      ...(capabilities.settledWorktreeCleanup === true ? [rule("worktreeSettledAfterDays")] : []),
      rule("worktreeUnchanged"),
      ...(capabilities.storageCleanupRun === true ? [rule("worktreeKeepWhen")] : []),
    ],
  };
}

function reportView(report: StorageCleanupReport) {
  const { removed, kept, failed } = report.counts;
  const omitted = report.omittedCount;
  return {
    summary:
      failed > 0
        ? `${removed} removed, ${kept} kept, ${failed} failed`
        : `${removed} removed, ${kept} kept`,
    entries: report.entries.map((entry) => {
      const size = storageCleanupEntrySize(entry);
      return {
        title:
          entry.kind === "worktree"
            ? (storageCleanupEntryFolder(entry) ?? "Worktrees")
            : entry.kind === "logs"
              ? "Rotated logs"
              : "Browser artifacts",
        reason: entry.reason,
        failed: entry.outcome === "failed",
        project: entry.projectPath,
        folder: entry.path,
        thread: entry.threadTitle,
        size: size
          ? [
              size.files === null
                ? null
                : `${size.files.toLocaleString("en-US")} ${size.files === 1 ? "file" : "files"}`,
              size.bytes === null ? null : formatBytes(size.bytes),
            ]
              .filter((part) => part !== null)
              .join(" · ")
          : null,
      };
    }),
    note:
      omitted > 0
        ? `${omitted.toLocaleString("en-US")} more ${omitted === 1 ? "result" : "results"}.`
        : report.entries.length === 0
          ? "Nothing needed cleanup."
          : null,
  };
}

/** One rule change as the web saves it: on the project's own custom rules, or environment-wide. */
export function settingsPatch(
  settings: ServerSettings,
  projectId: ProjectId | null,
  change: Change,
): ServerSettingsPatch {
  const value =
    typeof change.value === "number"
      ? clampRetentionDays(change.value, change.key === "worktreeSettledAfterDays" ? 0 : 1)
      : change.value;
  const patch = { [change.key]: value } as Partial<StorageCleanupSettings>;
  if (projectId === null)
    return { storageCleanup: patch, ...environmentWorktreeCleanupPatch(settings, patch) };
  return {
    projectSettingsOverrides: {
      [projectId]: {
        ...settings.projectSettingsOverrides[projectId],
        worktreeCleanup: customWorktreeCleanup(settings, projectId, patch),
      },
    },
  };
}

export function modePatch(
  settings: ServerSettings,
  projectId: ProjectId,
  mode: typeof Mode.Type,
): ServerSettingsPatch {
  return {
    projectSettingsOverrides: {
      [projectId]:
        mode === "inherit"
          ? clearProjectSettingsOverrides(settings, projectId, ["worktreeCleanup"])
          : {
              ...settings.projectSettingsOverrides[projectId],
              worktreeCleanup:
                mode === "off" ? { mode: "off" } : customWorktreeCleanup(settings, projectId, {}),
            },
    },
  };
}

export function make({ environmentId, registry, server }: Clients) {
  const config = server.configValueAtom(environmentId);
  const canWrite = server.updateSettings.permissionAtom(environmentId, {
    patch: { storageCleanup: {} },
  });
  const canRun = server.runStorageCleanup.permissionAtom(environmentId);
  const report = server.storageCleanupReport({ environmentId, input: {} });
  const database = server.databaseStorage({ environmentId, input: {} });

  const viewOf = (projectId: ProjectId | null) =>
    Atom.make((get) => {
      const current = get(config);
      if (!current) return null;
      const settings = current.settings;
      const capabilities = current.environment.capabilities;
      const writable = get(canWrite);
      const supported = capabilities.storageCleanup === true;
      const projectSupported = capabilities.projectWorktreeCleanup === true;
      const mode = worktreeCleanupMode(
        projectId === null ? null : resolveProjectSettings(settings, projectId),
      );
      const last = supported && capabilities.storageCleanupRun === true ? get(report) : null;
      const lastRun = last && AsyncResult.isSuccess(last) ? last.value : null;
      const storage =
        capabilities.databaseStorage === true
          ? AsyncResult.getOrElse(get(database), () => null)
          : null;
      const hasRules = hasStorageCleanupRules(settings);
      const failed = lastRun?.counts.failed ?? 0;
      return {
        writable,
        reason: writable ? null : NO_WRITE,
        environment: supported
          ? {
              notice: null,
              ...worktreeRows(current, null),
              retention: (["browserArtifactsAfterDays", "logsAfterDays"] as const).map((key) =>
                row(current, null, key, settings.storageCleanup[key]),
              ),
            }
          : { notice: UPDATE_SERVER, rules: [], advanced: [], retention: [] },
        project:
          projectId === null
            ? null
            : !projectSupported || !supported
              ? {
                  notice: projectSupported ? UPDATE_SERVER : UPDATE_SERVER_PROJECT,
                  mode,
                  modeNote: MODE_NOTES[mode],
                  modeLocked: null,
                  rules: [],
                  advanced: [],
                }
              : {
                  notice: null,
                  mode,
                  modeNote: MODE_NOTES[mode],
                  modeLocked: lockedBy(current, ["worktreeCleanup"]),
                  ...(mode === "custom"
                    ? worktreeRows(current, projectId)
                    : { rules: [], advanced: [] }),
                },
        cleanup:
          last === null
            ? null
            : {
                allowed: get(canRun),
                hasRules,
                note: hasRules ? null : "Turn on a cleanup rule to use this.",
                finishedAt: lastRun ? Date.parse(lastRun.finishedAt) : null,
                detail: lastRun
                  ? `${formatBytes(lastRun.bytesFreed)} recovered.` +
                    (failed > 0
                      ? ` ${failed} ${failed === 1 ? "item" : "items"} couldn't be removed.`
                      : "")
                  : AsyncResult.isFailure(last)
                    ? "Could not load the last run."
                    : last.waiting
                      ? "Loading last run…"
                      : "Cleanup hasn't run yet.",
                report: lastRun ? reportView(lastRun) : null,
              },
        database:
          storage && shouldRecommendDatabaseCompaction(storage)
            ? {
                note: `The database still holds ${(storage.reclaimableBytes / 1024 ** 3).toFixed(1)} GiB freed by history cleanup. Run this command on that machine to reclaim it. It restarts the background service. Quit the desktop app first if it hosts the environment.`,
                command: storage.compactCommand,
                failure:
                  storage.reclaimFailure === undefined
                    ? null
                    : `The last attempt failed: ${storage.reclaimFailure}`,
              }
            : null,
      };
    });

  const perform = Effect.fn("Armada.storageSettings.perform")(function* (
    request: Exclude<Request, { type: "observe" }>,
  ) {
    const current = registry.get(config);
    if (!current) return { error: RECONNECT };
    const settings = current.settings;
    const capabilities = current.environment.capabilities;
    if (capabilities.storageCleanup !== true) return { error: UPDATE_SERVER };
    if (request.type === "run") {
      if (capabilities.storageCleanupRun !== true) return { error: UPDATE_SERVER };
      if (!registry.get(canRun)) return { error: "This connection cannot run storage cleanup." };
      if (!hasStorageCleanupRules(settings))
        return { error: "Turn on a cleanup rule to use this." };
      const result = yield* server.runStorageCleanup.run(registry, {
        environmentId,
        input: {},
      });
      const failure = result.entries.find((entry) => entry.outcome === "failed");
      return failure ? { ran: true, error: `Cleanup failed: ${failure.reason}` } : { ran: true };
    }
    if (!registry.get(canWrite)) return { error: NO_WRITE };
    const projectId = request.projectId ?? null;
    if (projectId !== null && capabilities.projectWorktreeCleanup !== true)
      return { error: UPDATE_SERVER_PROJECT };
    if (request.type === "mode") {
      const locked = lockedBy(current, ["worktreeCleanup"]);
      if (locked) return { error: locked };
      yield* server.updateSettings.run(registry, {
        environmentId,
        input: { patch: modePatch(settings, request.projectId, request.mode) },
      });
      return { saved: true };
    }
    const { key } = request.change;
    if (projectId !== null && (key === "browserArtifactsAfterDays" || key === "logsAfterDays"))
      return { error: "This setting is environment-wide and cannot be overridden by a project." };
    if (
      (key === "worktreeSettledAfterDays" && capabilities.settledWorktreeCleanup !== true) ||
      (key === "worktreeKeepWhen" && capabilities.storageCleanupRun !== true)
    )
      return { error: UPDATE_SERVER };
    if (
      projectId !== null &&
      worktreeCleanupMode(resolveProjectSettings(settings, projectId)) !== "custom"
    )
      return { error: "Choose Custom to give this project its own rules." };
    const locked = lockedBy(current, lockPaths(key, projectId));
    if (locked) return { error: locked };
    yield* server.updateSettings.run(registry, {
      environmentId,
      input: { patch: settingsPatch(settings, projectId, request.change) },
    });
    return { saved: true };
  });

  return (id: number, request: Request) => {
    if (request.type === "observe")
      return AtomRegistry.toStream(registry, viewOf(request.projectId ?? null)).pipe(
        Stream.filter((value) => value !== null),
        Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
        Stream.map((value) => ({ type: "storageSettings", id, view: value })),
      );
    return Stream.fromEffect(
      perform(request).pipe(
        Effect.catch((cause) =>
          Effect.succeed({
            error:
              thrownErrorMessage(cause) ??
              (request.type === "run" ? "Could not run cleanup." : "Could not save this setting."),
          }),
        ),
        Effect.map((result) => ({ type: "storageSettings", id, ...result })),
      ),
    );
  };
}
