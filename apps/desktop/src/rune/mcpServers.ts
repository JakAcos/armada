import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  type AgentMcpServer,
  isManagedSettingPath,
  type McpGatewayServer,
  type McpServerConfig,
  mcpServerTransportSummary,
  type ServerConfig,
  suggestMcpServerName,
} from "@t3tools/contracts";
import { isAgentMcpServerOff } from "@t3tools/shared/agentTools";
import {
  configOf,
  draftOf,
  draftProblem,
  type McpServerDraft,
  type McpServerDraftProblem,
} from "@t3tools/shared/mcpServerForm";
import {
  classifyMcpServerGroup,
  configOf as savedConfig,
  formatAgentSourcesCompact,
  formatAgentSourcesDetail,
  isAgentMcpServerInT3,
  mcpServerNote,
  type McpServerNoteKind,
  sortAgentMcpServers,
} from "@t3tools/shared/mcpServerSettings";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";

const Form = Schema.Struct({
  name: Schema.String,
  kind: Schema.Literals(["stdio", "http"]),
  command: Schema.String,
  args: Schema.String,
  url: Schema.String,
  variables: Schema.Array(
    Schema.Struct({
      name: Schema.String,
      value: Schema.String,
      sensitive: Schema.Boolean,
      savedAs: Schema.optionalKey(Schema.String),
    }),
  ),
});
type Form = typeof Form.Type;

const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("observe") }),
  Schema.Struct({ type: Schema.Literal("toggle"), name: Schema.String, enabled: Schema.Boolean }),
  Schema.Struct({ type: Schema.Literal("remove"), name: Schema.String }),
  Schema.Struct({
    type: Schema.Literal("save"),
    mode: Schema.Union([
      Schema.Struct({ kind: Schema.Literal("add") }),
      Schema.Struct({ kind: Schema.Literal("edit"), name: Schema.String }),
      Schema.Struct({ kind: Schema.Literal("import"), agent: Schema.String }),
    ]),
    form: Form,
  }),
]);
type Request = typeof Request.Type;
export const Command = Schema.Struct({ action: Schema.Literal("mcpServers"), request: Request });

const NOTES: Record<McpServerNoteKind, string> = {
  "signed-in-turned-off": "Turned off. Armada still holds its sign-in.",
  "signed-in-local": "Runs on this machine. Armada still holds its sign-in.",
  "signed-in-insecure": "Plain HTTP to another machine. Armada still holds its sign-in.",
  unreachable: "Couldn't reach it to check for a sign-in.",
  headers: "Uses the headers set here.",
  "no-sign-in": "Needs no sign-in.",
  local: "Runs on this machine; agents start it themselves.",
  insecure: "Plain HTTP to another machine; Armada won't send it a sign-in.",
  "turned-off": "Turned off.",
};

/** Gateway status as one line of text; signing in stays in the web app. */
function gatewayStatus(server: McpGatewayServer, config: McpServerConfig | undefined) {
  const note = mcpServerNote(server, config);
  if (note) return NOTES[note.kind];
  const group = classifyMcpServerGroup(server);
  if (group === "signed-in") return "Signed in.";
  if (group === "needs-sign-in") return "Needs sign-in. Sign in from the web app.";
  return null;
}

/** What the native form edits; secrets the environment holds arrive empty with `savedAs`. */
export function formOf(draft: McpServerDraft): Form {
  return {
    name: draft.name,
    kind: draft.kind,
    command: draft.command,
    args: draft.args,
    url: draft.url,
    variables: draft.variables.map(({ name, value, sensitive, savedAs }) => ({
      name,
      value,
      sensitive,
      ...(savedAs === undefined ? {} : { savedAs }),
    })),
  };
}

/** The form laid over the saved draft, so what the native form can't edit is kept as the web keeps it. */
export function draftFrom(base: McpServerDraft, form: Form, kindEditable: boolean): McpServerDraft {
  const saved = new Set(base.variables.flatMap(({ savedAs }) => (savedAs ? [savedAs] : [])));
  return {
    ...base,
    name: form.name,
    kind: kindEditable ? form.kind : base.kind,
    command: form.command,
    args: form.args,
    url: form.url,
    variables: form.variables.map(({ name, value, sensitive, savedAs }, id) => ({
      id,
      name,
      value,
      sensitive,
      ...(savedAs !== undefined && saved.has(savedAs) ? { savedAs } : {}),
    })),
  };
}

function problemMessage(problem: McpServerDraftProblem, http: boolean) {
  switch (problem.field) {
    case "name":
      return problem.reason === "taken"
        ? "Armada already has a server with this name."
        : "Name: use lowercase letters, digits, - and _, starting with a letter.";
    case "command":
      return "Enter the command that starts the server.";
    case "url":
      return problem.reason === "missing"
        ? "Enter the server's URL."
        : "Enter an http:// or https:// URL.";
    case "clientId":
      return "Enter the client ID you registered.";
    case "issuer":
    case "tokenEndpoint":
      return "The sign-in client has an invalid address. Edit it in the web app.";
    case "variable": {
      const row = `${http ? "Header" : "Variable"} ${problem.id + 1}: `;
      if (problem.reason === "name") return row + "give it a name without spaces.";
      if (problem.reason === "duplicate") return row + "this name is already used above.";
      return row + "enter a value, or remove it.";
    }
  }
}

function lockedBy(config: ServerConfig | null, path: string) {
  const policy = config?.managedPolicy;
  return policy && isManagedSettingPath(policy, path) ? `Managed by ${policy.organization}.` : null;
}

const addLocked = (config: ServerConfig | null) =>
  config?.managedPolicy?.lockedSettings.includes("mcpServers")
    ? `Managed by ${config.managedPolicy.organization}.`
    : null;

export function make({ environmentId, registry, server }: Clients) {
  const config = server.configValueAtom(environmentId);
  const settingsAtom = server.settingsValueAtom(environmentId);
  const canManage = server.mcpGatewaySignInStart.permissionAtom(environmentId);
  const canWrite = server.updateSettings.permissionAtom(environmentId, {
    patch: { mcpServers: {} },
  });
  const gateway = server.mcpGatewayServers({ environmentId, input: {} });
  const agents = server.agentMcpServers({ environmentId, input: {} });

  const access = Atom.make((get) => {
    const manage = get(canManage);
    const write = get(canWrite);
    const settings = get(settingsAtom);
    return {
      manage,
      writable: manage && write && settings !== null,
      reason: !manage
        ? "This connection cannot manage MCP servers."
        : !write
          ? "This connection lacks permission to change settings on the selected environment."
          : null,
    };
  });

  const view = Atom.make((get) => {
    const settings = get(settingsAtom);
    if (!settings) return null;
    const current = get(config);
    const { manage, writable, reason } = get(access);
    const configs = settings.mcpServers;
    const names = new Set(Object.keys(configs));
    const status = manage ? AsyncResult.getOrElse(get(gateway), () => null) : null;
    const found = manage ? get(agents) : null;
    return {
      writable,
      reason,
      addLocked: addLocked(current),
      servers: Object.entries(configs)
        .toSorted(([a], [b]) => a.localeCompare(b))
        .map(([name, saved]) => {
          const gatewayServer = status?.servers.find((entry) => entry.name === name);
          return {
            name,
            summary: mcpServerTransportSummary(saved.transport),
            enabled: saved.enabled,
            locked: lockedBy(current, `mcpServers.${name}`),
            status: gatewayServer ? gatewayStatus(gatewayServer, saved) : null,
            form: formOf(draftOf(name, saved.transport)),
          };
        }),
      agents:
        found === null
          ? null
          : AsyncResult.isFailure(found)
            ? { error: "Couldn't read your agents' configs." }
            : !AsyncResult.isSuccess(found)
              ? { loading: true }
              : {
                  rows: sortAgentMcpServers(found.value.servers, configs).map((agent) => ({
                    name: agent.name,
                    from: formatAgentSourcesCompact(agent.sources),
                    detail: formatAgentSourcesDetail(agent.sources),
                    state: isAgentMcpServerOff(settings, agent.name)
                      ? "off"
                      : isAgentMcpServerInT3(agent, configs)
                        ? "added"
                        : agent.transport === undefined
                          ? "unsupported"
                          : "add",
                    dropped: agent.dropped,
                    form:
                      agent.transport === undefined
                        ? null
                        : formOf(draftOf(suggestMcpServerName(agent.name, names), agent.transport)),
                  })),
                },
    };
  });

  const agentServer = (name: string): AgentMcpServer | undefined => {
    const found = registry.get(agents);
    return AsyncResult.isSuccess(found)
      ? found.value.servers.find((entry) => entry.name === name)
      : undefined;
  };

  const write = (name: string, config: McpServerConfig | null) =>
    server.updateSettings.run(registry, {
      environmentId,
      input: { patch: { mcpServers: { [name]: config } } },
    });

  const perform = Effect.fn("Armada.mcpServers.perform")(function* (
    request: Exclude<Request, { type: "observe" }>,
  ) {
    const { writable, reason } = registry.get(access);
    if (!writable) return { error: reason ?? "Reconnect to change MCP servers." };
    const settings = registry.get(settingsAtom);
    const current = registry.get(config);
    if (!settings) return { error: "Reconnect to change MCP servers." };
    const configs = settings.mcpServers;
    switch (request.type) {
      case "toggle": {
        const saved = savedConfig(configs, request.name);
        if (!saved) return { error: "This MCP server no longer exists." };
        const locked = lockedBy(current, `mcpServers.${request.name}`);
        if (locked) return { error: locked };
        if (saved.enabled !== request.enabled)
          yield* write(request.name, { ...saved, enabled: request.enabled });
        return { saved: true };
      }
      case "remove": {
        const saved = savedConfig(configs, request.name);
        if (!saved) return { saved: true };
        const locked = lockedBy(current, `mcpServers.${request.name}`);
        if (locked) return { error: locked };
        // A grant left behind would outlive the server, out of reach of sign out.
        if (saved.transport.type === "http")
          yield* server.mcpGatewaySignOut.run(registry, {
            environmentId,
            input: { server: request.name, removingFrom: null },
          });
        yield* write(request.name, null);
        return { saved: true };
      }
      case "save": {
        const { mode, form } = request;
        const editing = mode.kind === "edit" ? savedConfig(configs, mode.name) : undefined;
        if (mode.kind === "edit" && !editing) return { error: "This MCP server no longer exists." };
        const agent = mode.kind === "import" ? agentServer(mode.agent) : undefined;
        if (mode.kind === "import" && !agent?.transport)
          return { error: "This agent's server is no longer available." };
        const base =
          mode.kind === "edit"
            ? draftOf(mode.name, editing?.transport)
            : draftOf("", agent?.transport);
        const draft = draftFrom(
          base,
          mode.kind === "edit" ? { ...form, name: mode.name } : form,
          mode.kind === "add",
        );
        const name = draft.name.trim();
        const locked =
          mode.kind === "edit" ? lockedBy(current, `mcpServers.${name}`) : addLocked(current);
        if (locked) return { error: locked };
        const taken = new Set(
          Object.keys(configs).filter((other) => mode.kind !== "edit" || other !== mode.name),
        );
        const problem = draftProblem(draft, taken);
        if (problem) return { error: problemMessage(problem, draft.kind === "http") };
        // An import is off only when every agent that names it has it switched off.
        const next = configOf(
          draft,
          editing ??
            (agent
              ? { enabled: agent.sources.some((source) => source.disabled !== true) }
              : undefined),
        );
        // T3's sign-in belongs to the address; signing out after a move would strand the old grant.
        const previous = editing?.transport;
        if (
          previous?.type === "http" &&
          (next.transport.type !== "http" || next.transport.url !== previous.url)
        )
          yield* server.mcpGatewaySignOut.run(registry, { environmentId, input: { server: name } });
        yield* write(name, next);
        return { saved: true };
      }
    }
  });

  return (id: number, request: Request) => {
    if (request.type === "observe")
      return AtomRegistry.toStream(registry, view).pipe(
        Stream.filter((value) => value !== null),
        Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
        Stream.map((value) => ({ type: "mcpServers", id, view: value })),
      );
    return Stream.fromEffect(
      perform(request).pipe(
        Effect.catch((cause) =>
          Effect.succeed({
            error: thrownErrorMessage(cause) ?? "Could not save MCP servers.",
          }),
        ),
        Effect.map((result) => ({ type: "mcpServers", id, ...result })),
      ),
    );
  };
}
