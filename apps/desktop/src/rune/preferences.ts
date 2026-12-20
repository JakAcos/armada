import {
  managedCapabilityDenial,
  managedRuntimeModeDenial,
} from "@t3tools/client-runtime/contract-labels";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  type BackgroundActivityProfile,
  DEFAULT_SERVER_SETTINGS,
  isManagedSettingPath,
  type ServerConfig,
  type ServerSettings,
  type ServerSettingsPatch,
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
import { parseSidebarAutoSettleAfterDays } from "@t3tools/shared/serverSettings";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";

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
  readonly confirm?: string;
  readonly confirmOff?: string;
};

/** What a value row reads from the selected environment's config. */
type Config = Pick<ServerConfig, "settings" | "managedPolicy"> & {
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
    };

/** A setting whose value is a choice, a number or text. Bridge and app compare values as text. */
type ValueEntry = {
  readonly kind: "value";
  readonly key: string;
  readonly group: string;
  readonly title: string;
  readonly shown: (config: Config) => boolean;
  readonly note: (config: Config) => string | undefined;
  readonly current: (settings: ServerSettings) => string;
  readonly control: (config: Config) => Control;
  readonly sample: ServerSettingsPatch;
  readonly patch: (config: Config, value: string) => ServerSettingsPatch | Refusal;
};

type Base = {
  readonly key: string;
  readonly group: string;
  readonly title: string;
  readonly note?: string;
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
    note: (config) =>
      spec.describe?.(config) ??
      spec.options.find((option) => option.value === spec.read(config.settings))?.note ??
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
    note: () => spec.note,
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
    note: () => spec.note,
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
  choice({
    key: "defaultRuntimeMode",
    group: "Threads",
    title: "Default permissions",
    note: "Default permissions for new threads. Projects can override them.",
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
] as const satisfies ReadonlyArray<SwitchEntry | ValueEntry>;

type Entry = (typeof entries)[number];
const switches = entries.filter(
  (entry): entry is Extract<Entry, SwitchEntry> => entry.kind === "switch",
);
const values = entries.filter(
  (entry): entry is Extract<Entry, ValueEntry> => entry.kind === "value",
);

const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("observe") }),
  Schema.Struct({
    type: Schema.Literal("toggle"),
    key: Schema.Literals(switches.map((entry) => entry.key)),
    previous: Schema.Boolean,
  }),
  Schema.Struct({
    type: Schema.Literal("set"),
    key: Schema.Literals(values.map((entry) => entry.key)),
    value: Schema.String,
    previous: Schema.String,
  }),
]);
export const Command = Schema.Struct({ action: Schema.Literal("preferences"), request: Request });

const STALE = "This setting changed. Review its current value.";
const NO_WRITE = "This connection lacks permission to change settings on the selected environment.";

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

export function make({ environmentId, server, registry }: Clients) {
  const config = server.configValueAtom(environmentId);
  const rows = entries.map((entry: SwitchEntry | ValueEntry) => ({
    entry,
    permission: server.updateSettings.permissionAtom(environmentId, {
      patch: entry.kind === "switch" ? { [entry.key]: true } : entry.sample,
    }),
  }));

  const view = Atom.make((get) => {
    const current = get(config);
    if (!current) return null;
    return rows.flatMap(({ entry, permission }): ReadonlyArray<Row> => {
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
          note: entry.note(current),
          blocked,
          writable: !blocked && get(permission),
          control: entry.control(current),
        },
      ];
    });
  });

  const apply = Effect.fn("Armada.preferences.apply")(function* (
    request: Exclude<typeof Request.Type, { type: "observe" }>,
  ) {
    const current = registry.get(config);
    const row = rows.find(({ entry }) => entry.key === request.key);
    if (!current || !row)
      return { error: "Reconnect the selected environment to change this setting." };
    let patch: ServerSettingsPatch;
    if (request.type === "toggle") {
      if (current.settings[request.key] !== request.previous) return { error: STALE };
      const blocked = denial(current, request.key);
      if (blocked) return { error: blocked };
      patch = { [request.key]: !request.previous };
    } else {
      if (row.entry.kind !== "value" || row.entry.current(current.settings) !== request.previous)
        return { error: STALE };
      const result = valuePatch(current, request.key, request.value);
      if ("error" in result) return { error: result.error };
      patch = result;
    }
    if (!registry.get(row.permission)) return { error: NO_WRITE };
    yield* server.updateSettings.run(registry, { environmentId, input: { patch } });
    return { ok: true };
  });

  return (id: number, request: typeof Request.Type) => {
    if (request.type === "observe")
      return AtomRegistry.toStream(registry, view).pipe(
        Stream.map((rows) => ({ type: "preferences", id, rows })),
      );
    return Stream.fromEffect(apply(request)).pipe(
      Stream.catch((cause) =>
        Stream.make({ error: thrownErrorMessage(cause) ?? "Could not change this setting." }),
      ),
      Stream.map((result) => ({ type: "preferences", id, ...result })),
    );
  };
}
