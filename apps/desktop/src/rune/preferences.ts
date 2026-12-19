import { managedCapabilityDenial } from "@t3tools/client-runtime/contract-labels";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  isManagedSettingPath,
  type ServerConfig,
  type ServerSettings,
  type ServerSettingsPatch,
} from "@t3tools/contracts";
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

type Entry = {
  readonly key: Toggle;
  readonly group: string;
  readonly title: string;
  readonly note?: string;
  readonly confirm?: string;
  readonly confirmOff?: string;
};

const entries = [
  {
    key: "keepAwakeWhileAgentsWork",
    group: "General",
    title: "Keep this machine awake while agents work",
    note: "Closing the lid can still put a laptop to sleep.",
  },
  {
    key: "continueThreadsAfterServerUpdate",
    group: "General",
    title: "Continue active threads after server updates",
  },
  { key: "enableProviderUpdateChecks", group: "General", title: "Check for provider updates" },
  {
    key: "autoUpdateProviders",
    group: "General",
    title: "Update providers automatically",
    confirm: "Allow this server to install new provider versions automatically?",
  },
  { key: "threadGroupsEnabled", group: "Threads", title: "Show thread groups" },
  {
    key: "promptSuggestionsEnabled",
    group: "Threads",
    title: "Suggest the next prompt",
    note: "Open Claude threads pick up changes after a restart.",
  },
  {
    key: "backgroundCompactionEnabled",
    group: "Threads",
    title: "Compact context in the background",
  },
  { key: "snoozeLimitedThreads", group: "Threads", title: "Snooze threads at usage limits" },
  {
    key: "autoResumeLimitedThreads",
    group: "Threads",
    title: "Resume threads when limits reset",
    confirm:
      "Agents can start working again and use your provider allowance without another prompt.",
  },
  {
    key: "sidebarAutoSettleOnMerge",
    group: "Threads",
    title: "Settle threads after their pull requests merge",
  },
  {
    key: "sidebarAutoSettleKeepPullRequests",
    group: "Threads",
    title: "Keep threads with open pull requests active",
  },
  {
    key: "requireConnectDeviceApproval",
    group: "Access",
    title: "Require approval for new Connect devices",
    confirmOff: "New Connect devices will no longer need approval from an existing trusted device.",
  },
  {
    key: "enablePreviewTunnel",
    group: "Access",
    title: "Allow preview tunnels",
    confirm: "Remote devices can reach previews on this machine through a tunnel.",
  },
  {
    key: "guestSharingEnabled",
    group: "Access",
    title: "Share threads with guests",
    note: "Turning this off pauses existing guest links.",
    confirm: "Existing guest links will start working again and new links can be created.",
  },
  {
    key: "enableAgentBrowserAccess",
    group: "Access",
    title: "Give agents browser access",
    note: "Projects can override this default.",
    confirm: "Agents can inspect and interact with pages in this server’s browser.",
  },
  { key: "enableDeviceSupport", group: "Access", title: "Enable simulators and emulators" },
  {
    key: "enableAgentDeviceAccess",
    group: "Access",
    title: "Give agents device access",
    confirm: "Agents will be able to see and control connected development devices.",
  },
  {
    key: "mcpGatewayEnabled",
    group: "Access",
    title: "Connect agents to signed-in MCP servers",
    confirm: "Agents will be able to use HTTP MCP connections signed in on this server.",
  },
  {
    key: "defaultAutoPull",
    group: "Source control",
    title: "Pull changes automatically by default",
    confirm: "Projects using the default can pull changes into their checkouts automatically.",
  },
  {
    key: "newWorktreesStartFromOrigin",
    group: "Source control",
    title: "Start new worktrees from origin",
  },
  { key: "fastWorktreeCheckout", group: "Source control", title: "Use fast worktree checkout" },
  { key: "ghqCloneLayout", group: "Source control", title: "Organize clones by host and owner" },
  {
    key: "removeAgentCreditsOnMerge",
    group: "Source control",
    title: "Remove agent credits on merge",
  },
  { key: "reviewGuidesEnabled", group: "Source control", title: "Enable review guides" },
] as const satisfies ReadonlyArray<Entry>;

const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("observe") }),
  Schema.Struct({
    type: Schema.Literal("toggle"),
    key: Schema.Literals(entries.map((entry) => entry.key)),
    previous: Schema.Boolean,
  }),
]);
export const Command = Schema.Struct({ action: Schema.Literal("preferences"), request: Request });

function denial(config: ServerConfig, key: Toggle) {
  const policy = config.managedPolicy;
  if (policy && isManagedSettingPath(policy, key)) return "Managed by " + policy.organization + ".";
  if (config.settings[key]) return undefined;
  if (key === "enablePreviewTunnel") return managedCapabilityDenial(policy, "previewTunnel");
  if (key === "guestSharingEnabled") return managedCapabilityDenial(policy, "connect");
  return undefined;
}

export function make({ environmentId, server, registry }: Clients) {
  const config = server.configValueAtom(environmentId);
  const rows = entries.map((entry: Entry) => ({
    entry,
    permission: server.updateSettings.permissionAtom(environmentId, {
      patch: { [entry.key]: true },
    }),
  }));
  const view = Atom.make((get) => {
    const current = get(config);
    if (!current) return null;
    return rows.map(({ entry, permission }) => {
      const { key, group, title, note } = entry;
      const enabled = current.settings[key];
      const blocked = denial(current, key);
      return {
        key,
        group,
        title,
        note,
        enabled,
        blocked,
        writable: !blocked && get(permission),
        confirm: enabled ? entry.confirmOff : entry.confirm,
      };
    });
  });

  const apply = Effect.fn("Armada.preferences.apply")(function* (
    request: Extract<typeof Request.Type, { type: "toggle" }>,
  ) {
    const { key, previous } = request;
    const current = registry.get(config);
    if (!current || current.settings[key] !== previous)
      return { error: "This setting changed. Review its current value." };
    const blocked = denial(current, key);
    if (blocked) return { error: blocked };
    yield* server.updateSettings.run(registry, {
      environmentId,
      input: { patch: { [key]: !previous } },
    });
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
