import {
  managedCapabilityDenial,
  managedRuntimeModeDenial,
} from "@t3tools/client-runtime/contract-labels";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  type BackgroundActivityProfile,
  DEFAULT_SERVER_SETTINGS,
  isManagedSettingPath,
  isNullableProjectSettingsOverride,
  isProviderAvailable,
  type ModelSelection,
  ProjectId,
  type ProjectScopedServerSettingKey,
  type ServerConfig,
  type ServerSettings,
  type ServerSettingsPatch,
  type T3ProjectFile,
  resolveReportedProviderEnabled,
  textGeneratorForSelection,
} from "@t3tools/contracts";
import {
  MAX_SIDEBAR_AUTO_SETTLE_AFTER_DAYS,
  MIN_SIDEBAR_AUTO_SETTLE_AFTER_DAYS,
} from "@t3tools/contracts/settings";
import {
  backgroundActivityProfileSettings,
  resolveBackgroundActivityProfileOption,
  resolveServerBackgroundActivitySettings,
} from "@t3tools/shared/backgroundActivitySettings";
import {
  applyProjectOverridesPatch,
  clearProjectOverrideField,
  isProjectScopedSettingKey,
  overrideChangesField,
} from "@t3tools/shared/projectSettingOverrides";
import { pickModelSelection } from "@t3tools/shared/model";
import {
  isModelHidden,
  type ModelSettingKey,
  modelSettingProviders,
  offersModel,
} from "@t3tools/shared/modelSettings";
import { resolveProjectSettings } from "@t3tools/shared/projectSettings";
import { parseSidebarAutoSettleAfterDays } from "@t3tools/shared/serverSettings";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";
import { readT3ProjectFile } from "./projectFile.ts";

type Toggle = {
  [K in keyof ServerSettings & keyof ServerSettingsPatch]: ServerSettings[K] extends boolean
    ? K
    : never;
}[keyof ServerSettings & keyof ServerSettingsPatch];

type SwitchEntry = {
  readonly kind: "switch";
  readonly key: Toggle;
  readonly group: string;
  readonly title: string;
  readonly note?: string;
  readonly projectNote?: string;
  readonly confirm?: string;
  readonly projectConfirm?: string;
  readonly confirmOff?: string;
};

/** What a value row reads from the selected environment's config. */
type Config = Pick<ServerConfig, "settings" | "managedPolicy" | "providers"> & {
  readonly environment: Pick<ServerConfig["environment"], "capabilities">;
};
type Refusal = { readonly error: string };
type Row = {
  readonly key: string;
  readonly group: string;
  readonly title: string;
  readonly note: string | undefined;
  readonly blocked: string | undefined;
  readonly writable: boolean;
  readonly confirm?: string | undefined;
  /** In a project, where the value comes from, and whether this project overrides it. */
  readonly source?: string;
  readonly overridden?: boolean;
  readonly control: Control;
};
type Control =
  | { readonly kind: "switch"; readonly on: boolean }
  | {
      readonly kind: "choice";
      readonly value: string;
      readonly options: ReadonlyArray<{ value: string; label: string; disabled: boolean }>;
    }
  | {
      readonly kind: "number";
      readonly value: number | null;
      readonly unit: string;
      readonly optional: boolean;
      readonly start: number;
    }
  | {
      readonly kind: "text";
      readonly value: string;
      readonly placeholder: string;
      readonly multiline: boolean;
    }
  | {
      readonly kind: "model";
      readonly value: string;
      readonly selection: { readonly instanceId: string; readonly model: string } | null;
      readonly label: string;
      /** The way back to nothing chosen, for a setting that can be unset. */
      readonly unset: string | null;
      /** Providers the app may list from its catalog, minus the models this setting refuses. */
      readonly accepts: ReadonlyArray<{
        readonly id: string;
        readonly skip: ReadonlyArray<string>;
      }>;
    };

/** A setting whose value is a choice, a number or text. Bridge and app compare values as text. */
type ValueEntry = {
  readonly kind: "value";
  readonly key: string;
  readonly group: string;
  readonly title: string;
  readonly shown: (config: Config) => boolean;
  readonly note: (config: Config, project: boolean) => string | undefined;
  readonly current: (settings: ServerSettings) => string;
  readonly control: (config: Config) => Control;
  readonly sample: ServerSettingsPatch;
  readonly patch: (config: Config, value: string) => ServerSettingsPatch | Refusal;
};

/** A setting whose value is a model, chosen from the providers the app already lists. */
type ModelEntry = {
  readonly kind: "model";
  readonly key: ModelSettingKey;
  readonly group: string;
  readonly title: string;
  readonly note: string;
  readonly projectNote: string;
  /** What the row shows when nothing is chosen, and the button that goes back to it. */
  readonly none: { readonly label: string; readonly action: string } | null;
  readonly shown: (config: Config) => boolean;
};

type Base = {
  readonly key: string;
  readonly group: string;
  readonly title: string;
  readonly note?: string;
  readonly projectNote?: string;
  readonly shown?: (config: Config) => boolean;
};
type Option<V> = { readonly value: V; readonly label: string; readonly note?: string };

function choice<const V extends string>(
  spec: Base & {
    readonly options: ReadonlyArray<Option<V>>;
    readonly read: (settings: ServerSettings) => string;
    readonly write: (value: V) => ServerSettingsPatch;
    readonly refuse?: (config: Config, value: V) => string | undefined;
    readonly describe?: (config: Config) => string | undefined;
  },
): ValueEntry {
  const refuse = (config: Config, value: V) => spec.refuse?.(config, value);
  return {
    kind: "value",
    ...spec,
    sample: spec.options[0] ? spec.write(spec.options[0].value) : {},
    shown: spec.shown ?? (() => true),
    note: (config, project) =>
      spec.describe?.(config) ??
      spec.options.find((option) => option.value === spec.read(config.settings))?.note ??
      (project ? spec.projectNote : undefined) ??
      spec.note,
    current: spec.read,
    control: (config) => ({
      kind: "choice",
      value: spec.read(config.settings),
      options: spec.options.map(({ value, label }) => ({
        value,
        label,
        disabled: refuse(config, value) !== undefined,
      })),
    }),
    patch: (config, value) => {
      const option = spec.options.find((candidate) => candidate.value === value);
      if (!option) return { error: "Choose one of the listed options." };
      const refused = refuse(config, option.value);
      return refused === undefined ? spec.write(option.value) : { error: refused };
    },
  };
}

function text(
  spec: Base & {
    readonly placeholder: string;
    readonly multiline?: boolean;
    readonly read: (settings: ServerSettings) => string;
    readonly write: (value: string) => ServerSettingsPatch;
  },
): ValueEntry {
  return {
    kind: "value",
    ...spec,
    shown: spec.shown ?? (() => true),
    note: (_, project) => (project ? spec.projectNote : undefined) ?? spec.note,
    current: spec.read,
    sample: spec.write(""),
    control: (config) => ({
      kind: "text",
      value: spec.read(config.settings),
      placeholder: spec.placeholder,
      multiline: spec.multiline ?? false,
    }),
    patch: (_, value) => spec.write(value.trim()),
  };
}

/** Days that can also be off: an empty value turns the setting off. */
function days(
  spec: Base & {
    readonly start: number;
    readonly invalid: string;
    readonly read: (settings: ServerSettings) => number | null;
    readonly parse: (draft: string) => number | null;
    readonly write: (value: number | null) => ServerSettingsPatch;
  },
): ValueEntry {
  const current = (settings: ServerSettings) => String(spec.read(settings) ?? "");
  return {
    kind: "value",
    ...spec,
    shown: spec.shown ?? (() => true),
    note: (_, project) => (project ? spec.projectNote : undefined) ?? spec.note,
    current,
    sample: spec.write(spec.start),
    control: (config) => ({
      kind: "number",
      value: spec.read(config.settings),
      unit: "days",
      optional: true,
      start: spec.start,
    }),
    patch: (_, value) => {
      if (value.trim() === "") return spec.write(null);
      const parsed = spec.parse(value);
      return parsed === null ? { error: spec.invalid } : spec.write(parsed);
    },
  };
}

function model(
  spec: Omit<ModelEntry, "kind" | "none" | "shown"> & Partial<Pick<ModelEntry, "none" | "shown">>,
): ModelEntry {
  return { kind: "model", none: null, shown: () => true, ...spec };
}

const PROFILE_LABELS: Record<BackgroundActivityProfile, string> = {
  balanced: "Balanced",
  performance: "Performance",
  "battery-saver": "Battery saver",
};

const entries = [
  {
    kind: "switch",
    key: "keepAwakeWhileAgentsWork",
    group: "General",
    title: "Keep this machine awake while agents work",
    note: "Closing the lid can still put a laptop to sleep.",
  },
  {
    kind: "switch",
    key: "continueThreadsAfterServerUpdate",
    group: "General",
    title: "Continue active threads after server updates",
  },
  {
    kind: "switch",
    key: "enableProviderUpdateChecks",
    group: "General",
    title: "Check for provider updates",
  },
  {
    kind: "switch",
    key: "autoUpdateProviders",
    group: "General",
    title: "Update providers automatically",
    confirm: "Allow this server to install new provider versions automatically?",
  },
  choice({
    key: "backgroundActivity",
    group: "General",
    title: "Background activity",
    options: [
      {
        value: "balanced",
        label: PROFILE_LABELS.balanced,
        note: "Pauses probes for idle clients, locked hosts, or low power mode.",
      },
      {
        value: "performance",
        label: PROFILE_LABELS.performance,
        note: "Allows scoped background probes while any subscribed client remains connected.",
      },
      {
        value: "battery-saver",
        label: PROFILE_LABELS["battery-saver"],
        note: "Also pauses background probes when the host or client is on battery.",
      },
      { value: "advanced", label: "Advanced" },
    ],
    read: resolveBackgroundActivityProfileOption,
    describe: ({ settings }) =>
      resolveBackgroundActivityProfileOption(settings) === "advanced"
        ? `Uses custom intervals. Shared policy: ${PROFILE_LABELS[resolveServerBackgroundActivitySettings(settings).profile]}.`
        : undefined,
    refuse: (_, value) =>
      value === "advanced" ? "Custom intervals can only be set from the web app." : undefined,
    write: (value) => (value === "advanced" ? {} : backgroundActivityProfileSettings(value)),
  }),
  choice({
    key: "agentFeedback.mode",
    group: "General",
    title: "Agent feedback",
    shown: (config) => config.environment.capabilities.agentFeedback === true,
    options: [
      { value: "off", label: "Off", note: "Agents send no feedback to the T3 team." },
      {
        value: "on-request",
        label: "When I ask",
        note: "When you ask, agents show you a short report about Armada and send it to the T3 team if you approve.",
      },
      {
        value: "auto",
        label: "Automatic",
        note: "Agents also report Armada problems they hit on their own, such as a T3 tool that failed.",
      },
    ],
    read: (settings) => settings.agentFeedback.mode,
    write: (mode) => ({ agentFeedback: { mode } }),
  }),
  model({
    key: "defaultModelSelection",
    group: "Threads",
    title: "Default model",
    note: "Default model for new threads. Projects can override it.",
    projectNote: "Model for new threads in this project.",
    none: { label: "Automatic", action: "Choose automatically" },
  }),
  choice({
    key: "defaultRuntimeMode",
    group: "Threads",
    title: "Default permissions",
    note: "Default permissions for new threads. Projects can override them.",
    projectNote: "Permissions for new threads in this project.",
    options: [
      { value: "approval-required", label: "Supervised" },
      { value: "auto-accept-edits", label: "Auto-accept edits" },
      { value: "auto", label: "Auto" },
      { value: "full-access", label: "Full access" },
    ],
    read: (settings) => settings.defaultRuntimeMode,
    describe: (config) => managedRuntimeModeDenial(config.managedPolicy, "full-access"),
    refuse: (config, mode) => managedRuntimeModeDenial(config.managedPolicy, mode),
    write: (defaultRuntimeMode) => ({ defaultRuntimeMode }),
  }),
  choice({
    key: "defaultThreadEnvMode",
    group: "Threads",
    title: "Default workspace",
    note: "Where new threads start. Projects and their t3.json can override it.",
    projectNote: "Where new threads in this project start.",
    options: [
      { value: "", label: "Default" },
      { value: "local", label: "Current checkout" },
      { value: "worktree", label: "New worktree" },
    ],
    read: (settings) => settings.defaultThreadEnvMode ?? "",
    write: (mode) => ({ defaultThreadEnvMode: mode === "" ? null : mode }),
  }),
  text({
    key: "addProjectBaseDirectory",
    group: "Threads",
    title: "Add project starts in",
    note: 'Leave empty to use "~/" when the Add Project browser opens.',
    placeholder: "~/",
    read: (settings) => settings.addProjectBaseDirectory,
    write: (addProjectBaseDirectory) => ({ addProjectBaseDirectory }),
  }),
  { kind: "switch", key: "threadGroupsEnabled", group: "Threads", title: "Show thread groups" },
  {
    kind: "switch",
    key: "promptSuggestionsEnabled",
    group: "Threads",
    title: "Suggest the next prompt",
    note: "Open Claude threads pick up changes after a restart.",
  },
  {
    kind: "switch",
    key: "backgroundCompactionEnabled",
    group: "Threads",
    title: "Compact context in the background",
  },
  choice({
    key: "responseStreamingMode",
    group: "Threads",
    title: "Response streaming",
    options: [
      {
        value: "turn",
        label: "Wait for the full response",
        note: "Text appears once the agent finishes its turn.",
      },
      {
        value: "paragraph",
        label: "Show finished paragraphs",
        note: "Each paragraph or code block appears as soon as it is complete.",
      },
    ],
    read: (settings) => settings.responseStreamingMode,
    write: (responseStreamingMode) => ({ responseStreamingMode }),
  }),
  model({
    key: "textGenerationModelSelection",
    group: "Threads",
    title: "Text generation model",
    note: "For thread titles and other generated text. Source control has its own setting.",
    projectNote: "For this project's thread titles and other generated text.",
  }),
  text({
    key: "threadTitleInstructions",
    group: "Threads",
    title: "Thread title instructions",
    note: "Appended to the prompt for new and regenerated thread titles.",
    placeholder: "Keep titles to a few words. Lead with the main subject.",
    multiline: true,
    read: (settings) => settings.threadTitleInstructions,
    write: (threadTitleInstructions) => ({ threadTitleInstructions }),
  }),
  {
    kind: "switch",
    key: "snoozeLimitedThreads",
    group: "Threads",
    title: "Snooze threads at usage limits",
  },
  {
    kind: "switch",
    key: "autoResumeLimitedThreads",
    group: "Threads",
    title: "Resume threads when limits reset",
    confirm:
      "Agents can start working again and use your provider allowance without another prompt.",
  },
  days({
    key: "sidebarAutoSettleAfterDays",
    group: "Threads",
    title: "Auto-settle inactive threads",
    note: "Sidebar threads with no activity for this long settle automatically. Any new activity un-settles a thread.",
    start: DEFAULT_SERVER_SETTINGS.sidebarAutoSettleAfterDays ?? 7,
    invalid: `Enter a whole number of days from ${MIN_SIDEBAR_AUTO_SETTLE_AFTER_DAYS} to ${MAX_SIDEBAR_AUTO_SETTLE_AFTER_DAYS}.`,
    read: (settings) => settings.sidebarAutoSettleAfterDays,
    parse: parseSidebarAutoSettleAfterDays,
    write: (sidebarAutoSettleAfterDays) => ({ sidebarAutoSettleAfterDays }),
  }),
  {
    kind: "switch",
    key: "sidebarAutoSettleOnMerge",
    group: "Threads",
    title: "Settle threads after their pull requests merge",
  },
  {
    kind: "switch",
    key: "sidebarAutoSettleKeepPullRequests",
    group: "Threads",
    title: "Keep threads with open pull requests active",
  },
  {
    kind: "switch",
    key: "requireConnectDeviceApproval",
    group: "Access",
    title: "Require approval for new Connect devices",
    confirmOff: "New Connect devices will no longer need approval from an existing trusted device.",
  },
  {
    kind: "switch",
    key: "enablePreviewTunnel",
    group: "Access",
    title: "Allow preview tunnels",
    confirm: "Remote devices can reach previews on this machine through a tunnel.",
  },
  {
    kind: "switch",
    key: "guestSharingEnabled",
    group: "Access",
    title: "Share threads with guests",
    note: "Turning this off pauses existing guest links.",
    confirm: "Existing guest links will start working again and new links can be created.",
  },
  {
    kind: "switch",
    key: "enableAgentBrowserAccess",
    group: "Access",
    title: "Give agents browser access",
    note: "Projects can override this default.",
    projectNote:
      "Allow agents in this project to use the shared browser. Applies when the agent session next starts.",
    confirm: "Agents can inspect and interact with pages in this server’s browser.",
  },
  {
    kind: "switch",
    key: "enableDeviceSupport",
    group: "Access",
    title: "Enable simulators and emulators",
  },
  {
    kind: "switch",
    key: "enableAgentDeviceAccess",
    group: "Access",
    title: "Give agents device access",
    confirm: "Agents will be able to see and control connected development devices.",
  },
  {
    kind: "switch",
    key: "mcpGatewayEnabled",
    group: "Access",
    title: "Connect agents to signed-in MCP servers",
    confirm: "Agents will be able to use HTTP MCP connections signed in on this server.",
  },
  {
    kind: "switch",
    key: "defaultAutoPull",
    group: "Source control",
    title: "Pull changes automatically by default",
    confirm: "Projects using the default can pull changes into their checkouts automatically.",
    projectConfirm: "This project can pull changes into its checkouts automatically.",
  },
  choice({
    key: "pullRequestMergeMethod",
    group: "Source control",
    title: "Default merge method",
    note: "Pull requests start with this method. Last selected reuses whatever you chose most recently on this device.",
    options: [
      { value: "", label: "Last selected" },
      { value: "merge", label: "Merge" },
      { value: "squash", label: "Squash and merge" },
      { value: "rebase", label: "Rebase and merge" },
    ],
    read: (settings) => settings.pullRequestMergeMethod ?? "",
    write: (method) => ({ pullRequestMergeMethod: method === "" ? null : method }),
  }),
  choice({
    key: "sourceControlWritingStyle.mode",
    group: "Source control",
    title: "Commit and pull request writing",
    options: [
      {
        value: "repo_conventions",
        label: "Repository conventions",
        note: "Commit messages and pull request titles and descriptions match each project's history.",
      },
      {
        value: "conventional_commits",
        label: "Conventional Commits",
        note: "Conventional Commit prefixes, with short pull request titles and descriptions.",
      },
      {
        value: "custom",
        label: "Custom instructions",
        note: "Your instructions shape commit messages and pull request titles and descriptions.",
      },
    ],
    read: (settings) => settings.sourceControlWritingStyle.mode,
    write: (mode) => ({ sourceControlWritingStyle: { mode } }),
  }),
  text({
    key: "sourceControlWritingStyle.customInstructions",
    group: "Source control",
    title: "Custom commit and pull request instructions",
    shown: (config) => config.settings.sourceControlWritingStyle.mode === "custom",
    placeholder:
      "Keep commit subjects under 60 characters. Keep pull request descriptions short and plain.",
    multiline: true,
    read: (settings) => settings.sourceControlWritingStyle.customInstructions,
    write: (customInstructions) => ({ sourceControlWritingStyle: { customInstructions } }),
  }),
  model({
    key: "sourceControlWriterModelSelection",
    group: "Source control",
    title: "Source control writer model",
    note: "Model for commit messages, pull request text, and branch names. When not set, the text generation model writes them.",
    projectNote:
      "Model for this project's commit messages, pull request text, and branch names. When not set, the text generation model writes them.",
    none: { label: "Text generation model", action: "Use text generation model" },
  }),
  {
    kind: "switch",
    key: "removeAgentCreditsOnMerge",
    group: "Source control",
    title: "Remove agent credits on merge",
  },
  {
    kind: "switch",
    key: "reviewGuidesEnabled",
    group: "Source control",
    title: "Enable review guides",
  },
  model({
    key: "reviewGuideModelSelection",
    group: "Source control",
    title: "Review guide model",
    note: "Must be a coding agent: it reads the pull request over many steps. When not set, review guides use the writer model, or Codex or Claude if that model is a text generator.",
    projectNote:
      "Must be a coding agent: it reads the pull request over many steps. When not set, review guides use the writer model, or Codex or Claude if that model is a text generator.",
    shown: (config) => config.settings.reviewGuidesEnabled,
    none: { label: "Source control writer model", action: "Use writer model" },
  }),
  text({
    key: "reviewGuideInstructions",
    group: "Source control",
    title: "Review guide instructions",
    note: "Your preferences for review guides: what to show first, dwell on, or skip. The guide's format and coverage stay the same.",
    shown: (config) => config.settings.reviewGuidesEnabled,
    placeholder:
      "Show service interfaces before implementations. Skip test files unless they change behavior. Keep summaries to two sentences.",
    multiline: true,
    read: (settings) => settings.reviewGuideInstructions,
    write: (reviewGuideInstructions) => ({ reviewGuideInstructions }),
  }),
  text({
    key: "worktreesDirectory",
    group: "Source control",
    title: "Worktree location",
    note: "Folder where new worktrees are created, on any drive, such as D:\\worktrees or ~/worktrees. Existing worktrees stay where they are. Leave empty to use the T3 home folder.",
    shown: (config) => config.environment.capabilities.worktreesDirectory === true,
    placeholder: "Default",
    read: (settings) => settings.worktreesDirectory,
    write: (worktreesDirectory) => ({ worktreesDirectory }),
  }),
  {
    kind: "switch",
    key: "newWorktreesStartFromOrigin",
    group: "Source control",
    title: "Start new worktrees from origin",
  },
  choice({
    key: "worktreeSubmodules",
    group: "Source control",
    title: "Worktree submodules",
    note: "How new worktrees populate git submodules. Projects and their t3.json can override it.",
    projectNote: "How new worktrees in this project populate git submodules.",
    options: [
      { value: "", label: "Default" },
      { value: "recursive", label: "Recursive" },
      { value: "top-level", label: "Top level only" },
      { value: "none", label: "Skip" },
    ],
    read: (settings) => settings.worktreeSubmodules ?? "",
    write: (mode) => ({ worktreeSubmodules: mode === "" ? null : mode }),
  }),
  choice({
    key: "branchNamingMode",
    group: "Source control",
    title: "Worktree branch naming",
    note: "Choose how new worktree branches are named from your first message.",
    options: [
      { value: "static", label: "Static prefix" },
      {
        value: "semantic",
        label: "Semantic prefix",
        note: "The model chooses a prefix that describes the work, such as feat/add-search, fix/login-timeout, or refactor/auth.",
      },
      { value: "custom", label: "Custom instructions" },
    ],
    read: (settings) => settings.branchNamingMode,
    write: (branchNamingMode) => ({ branchNamingMode }),
  }),
  text({
    key: "branchNamePrefix",
    group: "Source control",
    title: "Branch prefix",
    note: "For example, t3 or t3/ produces t3/add-search. Leave empty for no prefix.",
    shown: (config) => config.settings.branchNamingMode === "static",
    placeholder: "No prefix",
    read: (settings) => settings.branchNamePrefix,
    write: (branchNamePrefix) => ({ branchNamePrefix }),
  }),
  text({
    key: "branchNameInstructions",
    group: "Source control",
    title: "Branch naming instructions",
    note: "Appended to the naming prompt. The model returns the complete branch name; no prefix or suffix is added.",
    shown: (config) => config.settings.branchNamingMode === "custom",
    placeholder: "Use feat/ followed by the issue ID and a short description.",
    multiline: true,
    read: (settings) => settings.branchNameInstructions,
    write: (branchNameInstructions) => ({ branchNameInstructions }),
  }),
  {
    kind: "switch",
    key: "fastWorktreeCheckout",
    group: "Source control",
    title: "Use fast worktree checkout",
  },
  {
    kind: "switch",
    key: "ghqCloneLayout",
    group: "Source control",
    title: "Organize clones by host and owner",
  },
] as const satisfies ReadonlyArray<SwitchEntry | ValueEntry | ModelEntry>;

type Entry = (typeof entries)[number];
const switches = entries.filter(
  (entry): entry is Extract<Entry, SwitchEntry> => entry.kind === "switch",
);
const values = entries.filter(
  (entry): entry is Extract<Entry, ValueEntry> => entry.kind === "value",
);
const models = entries.filter(
  (entry): entry is Extract<Entry, ModelEntry> => entry.kind === "model",
);

const topKey = (key: string) => key.split(".", 1)[0] ?? key;
const fieldOf = (key: string) => (key.includes(".") ? key.slice(key.indexOf(".") + 1) : undefined);
/** Rows a project can override: for a dotted key, its top-level setting decides. */
const projectEntries = entries.filter((entry: SwitchEntry | ValueEntry | ModelEntry) =>
  isProjectScopedSettingKey(topKey(entry.key)),
);

const ProjectScope = { projectId: Schema.optionalKey(ProjectId) };
const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("observe"), ...ProjectScope }),
  Schema.Struct({
    type: Schema.Literal("toggle"),
    key: Schema.Literals(switches.map((entry) => entry.key)),
    previous: Schema.Boolean,
    ...ProjectScope,
  }),
  Schema.Struct({
    type: Schema.Literal("set"),
    key: Schema.Literals(values.map((entry) => entry.key)),
    value: Schema.String,
    previous: Schema.String,
    ...ProjectScope,
  }),
  Schema.Struct({
    type: Schema.Literal("model"),
    key: Schema.Literals(models.map((entry) => entry.key)),
    /** Omitted to go back to nothing chosen. */
    selection: Schema.optionalKey(
      Schema.Struct({ instanceId: Schema.String, model: Schema.String }),
    ),
    previous: Schema.String,
    ...ProjectScope,
  }),
  Schema.Struct({
    type: Schema.Literal("clear"),
    key: Schema.Literals(projectEntries.map((entry) => entry.key)),
    previous: Schema.String,
    projectId: ProjectId,
  }),
]);
type Request = typeof Request.Type;
export const Command = Schema.Struct({ action: Schema.Literal("preferences"), request: Request });

const STALE = "This setting changed. Review its current value.";
const NO_WRITE = "This connection lacks permission to change settings on the selected environment.";
const UPDATE_SERVER_PROJECT = "Update this environment's server to set project overrides.";
const SOURCES = {
  project: "Overridden for this project",
  "t3.json": "Inherited from the repository's t3.json",
  environment: "Inherited from environment",
} as const;

function locked(config: Config, path: string) {
  const policy = config.managedPolicy;
  return policy && isManagedSettingPath(policy, path)
    ? "Managed by " + policy.organization + "."
    : undefined;
}

function denial(config: ServerConfig, key: Toggle) {
  const policy = config.managedPolicy;
  const managed = locked(config, key);
  if (managed) return managed;
  if (config.settings[key]) return undefined;
  if (key === "enablePreviewTunnel") return managedCapabilityDenial(policy, "previewTunnel");
  if (key === "guestSharingEnabled") return managedCapabilityDenial(policy, "connect");
  return undefined;
}

/** The patch the web sends for this value, or why the bridge refuses it. */
export function valuePatch(config: Config, key: string, value: string) {
  const entry = values.find((candidate) => candidate.key === key);
  if (!entry || !entry.shown(config))
    return { error: "This setting is not available on this environment." };
  const managed = locked(config, entry.key);
  return managed ? { error: managed } : entry.patch(config, value);
}

const CHOOSE_MODEL = "Choose one of the listed models.";
const modelValue = (selection: ModelSelection | null) =>
  selection === null ? "" : JSON.stringify([selection.instanceId, selection.model]);

/** The providers and models a model setting accepts, as the web's settings pickers offer them. */
function modelOffers(config: Config, projectId: ProjectId | null, key: ModelSettingKey) {
  return modelSettingProviders(key, config.providers, config.settings).flatMap((provider) =>
    isProviderAvailable(provider) &&
    resolveReportedProviderEnabled(config.settings, projectId, provider)
      ? [
          {
            provider,
            models: provider.models.filter(
              (candidate) =>
                offersModel(key, candidate) &&
                !isModelHidden(config.settings, provider.instanceId, candidate.slug),
            ),
          },
        ]
      : [],
  );
}

function modelLabel(config: Config, { instanceId, model }: ModelSelection) {
  const generator = textGeneratorForSelection(config.settings, instanceId);
  if (generator) return `${generator.label ?? instanceId} · ${model}`;
  const provider = config.providers.find((candidate) => candidate.instanceId === instanceId);
  if (!provider) return `${instanceId} · ${model}`;
  const name = provider.models.find((candidate) => candidate.slug === model)?.name ?? model;
  return `${provider.displayName ?? provider.driver} · ${name}`;
}

/** `settings` holds the values the row shows; `config` and `projectId` decide what it accepts. */
function modelControl(
  entry: ModelEntry,
  config: Config,
  settings: ServerSettings,
  projectId: ProjectId | null,
): Control {
  const selection = settings[entry.key];
  return {
    kind: "model",
    value: modelValue(selection),
    selection: selection && { instanceId: selection.instanceId, model: selection.model },
    label: selection ? modelLabel(config, selection) : (entry.none?.label ?? ""),
    unset: selection && entry.none ? entry.none.action : null,
    accepts: modelOffers(config, projectId, entry.key).map(({ provider, models }) => ({
      id: provider.instanceId,
      skip: provider.models
        .filter((candidate) => !models.includes(candidate))
        .map((candidate) => candidate.slug),
    })),
  };
}

function writeModel(key: ModelSettingKey, value: ModelSelection | null): ServerSettingsPatch {
  if (key === "textGenerationModelSelection")
    return value === null ? {} : { textGenerationModelSelection: value };
  return { [key]: value };
}

/**
 * The patch that chooses a listed model, or goes back to nothing chosen. Ids come from the
 * environment's own snapshot; the app's only pick one. A model the user keeps keeps its options.
 */
function modelPatch(
  config: Config,
  projectId: ProjectId | null,
  entry: ModelEntry,
  current: ModelSelection | null,
  choice: { readonly instanceId: string; readonly model: string } | undefined,
): ServerSettingsPatch | Refusal {
  if (choice === undefined)
    return entry.none ? writeModel(entry.key, null) : { error: CHOOSE_MODEL };
  const offer = modelOffers(config, projectId, entry.key).find(
    ({ provider }) => provider.instanceId === choice.instanceId,
  );
  const chosen = offer?.models.find((candidate) => candidate.slug === choice.model);
  if (!offer || !chosen) return { error: CHOOSE_MODEL };
  return writeModel(entry.key, pickModelSelection(current, offer.provider.instanceId, chosen.slug));
}

/** An environment-wide model change, or why the bridge refuses it. */
export function environmentModelPatch(
  config: Config,
  change: Extract<Request, { type: "model" }>,
): ServerSettingsPatch | Refusal {
  const entry = models.find((candidate) => candidate.key === change.key);
  if (!entry || !entry.shown(config))
    return { error: "This setting is not available on this environment." };
  const managed = locked(config, entry.key);
  if (managed) return { error: managed };
  const current = config.settings[entry.key];
  if (modelValue(current) !== change.previous) return { error: STALE };
  return modelPatch(config, null, entry, current, change.selection);
}

/** The settings a project resolves to, as the web resolves a project scope's target. */
function projectScope(
  config: Config,
  projectId: ProjectId,
  file: T3ProjectFile | null | undefined,
) {
  const resolved =
    file === undefined
      ? resolveProjectSettings(config.settings, projectId)
      : resolveProjectSettings(config.settings, projectId, null, file);
  // A file-backed setting nothing sets shows its built-in value, not the environment's null.
  const effective: ServerSettings = resolveProjectSettings(
    resolved.settings,
    null,
    null,
    null,
  ).settings;
  const source = (key: string) => {
    const top = topKey(key) as ProjectScopedServerSettingKey;
    const from = resolved.sources[top];
    // An override that leaves this row's field alone is inherited for this row.
    return from === "project" &&
      !overrideChangesField(resolved.settings[top], config.settings[top], fieldOf(key))
      ? "environment"
      : from;
  };
  return { config: { ...config, settings: effective }, source };
}

/** A choice a project cannot store as null has no "Default" there: clearing the override is the way back. */
function projectControl(entry: ValueEntry, config: Config): Control {
  const control = entry.control(config);
  return control.kind === "choice" &&
    !isNullableProjectSettingsOverride(topKey(entry.key) as ProjectScopedServerSettingKey)
    ? { ...control, options: control.options.filter((option) => option.value !== "") }
    : control;
}

export function projectRows(
  config: Config,
  projectId: ProjectId,
  file: T3ProjectFile | null | undefined,
  writable: boolean,
) {
  if (config.environment.capabilities.projectSettingsOverrides !== true)
    return { notice: UPDATE_SERVER_PROJECT, rows: [] };
  const scope = projectScope(config, projectId, file);
  const rows = projectEntries.flatMap(
    (entry: SwitchEntry | ValueEntry | ModelEntry): ReadonlyArray<Row> => {
      const { key, group, title } = entry;
      const blocked = locked(config, topKey(key));
      const source = scope.source(key);
      const base = {
        key,
        group,
        title,
        blocked,
        writable: !blocked && writable,
        source: SOURCES[source],
        overridden: source === "project",
      };
      if (entry.kind === "switch") {
        const on = scope.config.settings[entry.key];
        return [
          {
            ...base,
            note: entry.projectNote ?? entry.note,
            confirm: on ? entry.confirmOff : (entry.projectConfirm ?? entry.confirm),
            control: { kind: "switch", on },
          },
        ];
      }
      if (!entry.shown(scope.config)) return [];
      if (entry.kind === "model")
        return [
          {
            ...base,
            note: entry.projectNote,
            control: modelControl(entry, config, scope.config.settings, projectId),
          },
        ];
      return [
        {
          ...base,
          note: entry.note(scope.config, true),
          control: projectControl(entry, scope.config),
        },
      ];
    },
  );
  return { notice: null, rows };
}

/**
 * One change to a project's row, written into `projectSettingsOverrides` the way the web writes
 * it, or why the bridge refuses it. `previous` is the value the row showed for this project.
 */
export function projectPatch(
  config: Config,
  projectId: ProjectId,
  file: T3ProjectFile | null | undefined,
  change: Exclude<Request, { type: "observe" }>,
): ServerSettingsPatch | Refusal {
  const entry = projectEntries.find((candidate) => candidate.key === change.key);
  if (!entry)
    return { error: "This setting is environment-wide and cannot be overridden by a project." };
  if (config.environment.capabilities.projectSettingsOverrides !== true)
    return { error: UPDATE_SERVER_PROJECT };
  const scope = projectScope(config, projectId, file);
  const settings = config.settings;
  const top = topKey(entry.key) as ProjectScopedServerSettingKey;
  const shown =
    entry.kind === "switch"
      ? String(scope.config.settings[entry.key])
      : !entry.shown(scope.config)
        ? undefined
        : entry.kind === "model"
          ? modelValue(scope.config.settings[entry.key])
          : entry.current(scope.config.settings);
  if (shown === undefined || shown !== String(change.previous)) return { error: STALE };
  const managed = locked(config, top);
  if (managed) return { error: managed };
  if (change.type === "clear") {
    if (scope.source(entry.key) !== "project") return { error: STALE };
    return {
      projectSettingsOverrides: {
        [projectId]: clearProjectOverrideField(settings, projectId, [top], fieldOf(entry.key)),
      },
    };
  }
  let patch: ServerSettingsPatch | Refusal;
  if (entry.kind === "switch") {
    patch = { [entry.key]: !change.previous };
  } else if (entry.kind === "model") {
    if (change.type !== "model") return { error: CHOOSE_MODEL };
    patch = modelPatch(
      config,
      projectId,
      entry,
      scope.config.settings[entry.key],
      change.selection,
    );
  } else {
    const control = projectControl(entry, scope.config);
    if (
      change.type !== "set" ||
      (control.kind === "choice" &&
        !control.options.some((option) => option.value === change.value))
    )
      return { error: "Choose one of the listed options." };
    patch = entry.patch(scope.config, change.value);
  }
  if ("error" in patch) return patch;
  return {
    projectSettingsOverrides: {
      [projectId]: applyProjectOverridesPatch(
        settings.projectSettingsOverrides[projectId] ?? {},
        settings,
        projectId,
        patch,
      ),
    },
  };
}

export function make({ environmentId, server, registry, shells }: Clients) {
  const config = server.configValueAtom(environmentId);
  const shellState = shells.stateValueAtom(environmentId);
  const rows = entries.map((entry: SwitchEntry | ValueEntry | ModelEntry) => ({
    entry,
    permission: server.updateSettings.permissionAtom(environmentId, {
      patch:
        entry.kind === "switch"
          ? { [entry.key]: true }
          : entry.kind === "model"
            ? writeModel(entry.key, DEFAULT_SERVER_SETTINGS.textGenerationModelSelection)
            : entry.sample,
    }),
  }));
  const projectPermission = server.updateSettings.permissionAtom(environmentId, {
    patch: { projectSettingsOverrides: {} },
  });
  // Read when the panel opens, as the web reads it when its project scope opens.
  const projectFiles = new Map<ProjectId, T3ProjectFile | null | undefined>();
  const readProjectFile = Effect.fn("Armada.preferences.readProjectFile")(function* (
    projectId: ProjectId,
  ) {
    const project = Option.getOrNull(registry.get(shellState).snapshot)?.projects.find(
      (candidate) => candidate.id === projectId,
    );
    // Without the file the project still resolves, only without its t3.json tier.
    const file = project
      ? yield* readT3ProjectFile(environmentId, project.workspaceRoot)
      : undefined;
    projectFiles.set(projectId, file);
  });

  const viewOf = (projectId: ProjectId | null) =>
    Atom.make((get) => {
      const current = get(config);
      if (!current) return { rows: null, project: null };
      const environment = rows.flatMap(({ entry, permission }): ReadonlyArray<Row> => {
        const { key, group, title } = entry;
        if (entry.kind === "switch") {
          const on = current.settings[entry.key];
          const blocked = denial(current, entry.key);
          return [
            {
              key,
              group,
              title,
              note: entry.note,
              blocked,
              writable: !blocked && get(permission),
              confirm: on ? entry.confirmOff : entry.confirm,
              control: { kind: "switch", on },
            },
          ];
        }
        if (!entry.shown(current)) return [];
        const blocked = locked(current, key);
        return [
          {
            key,
            group,
            title,
            note: entry.kind === "model" ? entry.note : entry.note(current, false),
            blocked,
            writable: !blocked && get(permission),
            control:
              entry.kind === "model"
                ? modelControl(entry, current, current.settings, null)
                : entry.control(current),
          },
        ];
      });
      return {
        rows: environment,
        project:
          projectId === null
            ? null
            : projectRows(current, projectId, projectFiles.get(projectId), get(projectPermission)),
      };
    });

  const apply = Effect.fn("Armada.preferences.apply")(function* (
    request: Exclude<Request, { type: "observe" }>,
  ) {
    const current = registry.get(config);
    const row = rows.find(({ entry }) => entry.key === request.key);
    if (!current || !row)
      return { error: "Reconnect the selected environment to change this setting." };
    const projectId = request.projectId ?? null;
    if (projectId !== null) {
      const patch = projectPatch(current, projectId, projectFiles.get(projectId), request);
      if ("error" in patch) return { error: patch.error };
      if (!registry.get(projectPermission)) return { error: NO_WRITE };
      const saved = yield* server.updateSettings.run(registry, { environmentId, input: { patch } });
      // Older servers drop override keys they do not know, as the web reports after a save.
      if (
        request.type !== "clear" &&
        !Object.hasOwn(saved.projectSettingsOverrides[projectId] ?? {}, topKey(request.key))
      )
        return { error: "This environment does not support this setting. Update Armada on it." };
      return { ok: true };
    }
    let patch: ServerSettingsPatch;
    if (request.type === "toggle") {
      if (current.settings[request.key] !== request.previous) return { error: STALE };
      const blocked = denial(current, request.key);
      if (blocked) return { error: blocked };
      patch = { [request.key]: !request.previous };
    } else if (request.type === "set") {
      if (row.entry.kind !== "value" || row.entry.current(current.settings) !== request.previous)
        return { error: STALE };
      const result = valuePatch(current, request.key, request.value);
      if ("error" in result) return { error: result.error };
      patch = result;
    } else if (request.type === "model") {
      const result = environmentModelPatch(current, request);
      if ("error" in result) return { error: result.error };
      patch = result;
    } else return { error: STALE };
    if (!registry.get(row.permission)) return { error: NO_WRITE };
    yield* server.updateSettings.run(registry, { environmentId, input: { patch } });
    return { ok: true };
  });

  return (id: number, request: Request) => {
    if (request.type === "observe") {
      const projectId = request.projectId ?? null;
      return Stream.unwrap(
        (projectId === null ? Effect.void : readProjectFile(projectId)).pipe(
          Effect.map(() => AtomRegistry.toStream(registry, viewOf(projectId))),
        ),
      ).pipe(Stream.map((view) => ({ type: "preferences", id, ...view })));
    }
    return Stream.fromEffect(apply(request)).pipe(
      Stream.catch((cause) =>
        Stream.make({ error: thrownErrorMessage(cause) ?? "Could not change this setting." }),
      ),
      Stream.map((result) => ({ type: "preferences", id, ...result })),
    );
  };
}
