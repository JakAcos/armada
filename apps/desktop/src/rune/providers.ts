import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  buildProviderInstanceOverridePatch,
  providerInstanceFieldsDropped,
} from "@t3tools/client-runtime/provider-settings";
import {
  ProjectId,
  ProviderAuthCancelInput,
  ProviderAuthCompleteInput,
  ProviderAuthRemoveMethodInput,
  ProviderAuthRespondInput,
  ProviderAuthStartInput,
  ProviderInstallCancelInput,
  ProviderInstanceId,
  ProviderSetupInput,
  resolveProviderInstanceEnabled,
  type EnvironmentId,
} from "@t3tools/contracts";
import { DEFAULT_SERVER_SETTINGS } from "@t3tools/contracts/settings";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";
import { describe, Edit, mutation } from "./providerConfig.ts";

const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("observe") }),
  Schema.Struct({ type: Schema.Literal("edit"), edit: Edit }),
  Schema.Struct({
    type: Schema.Literal("project"),
    instanceId: ProviderInstanceId,
    projectId: ProjectId,
    enabled: Schema.NullOr(Schema.Boolean),
  }),
  Schema.Struct({
    type: Schema.Literal("refresh"),
    instanceId: Schema.optionalKey(ProviderInstanceId),
  }),
  Schema.Struct({
    type: Schema.Literals(["auth", "installInfo", "logout", "install", "uninstall", "update"]),
    input: ProviderSetupInput,
  }),
  Schema.Struct({ type: Schema.Literal("cancelInstall"), input: ProviderInstallCancelInput }),
  Schema.Struct({ type: Schema.Literal("start"), input: ProviderAuthStartInput }),
  Schema.Struct({ type: Schema.Literal("cancel"), input: ProviderAuthCancelInput }),
  Schema.Struct({ type: Schema.Literal("complete"), input: ProviderAuthCompleteInput }),
  Schema.Struct({ type: Schema.Literal("respond"), input: ProviderAuthRespondInput }),
  Schema.Struct({ type: Schema.Literal("removeAccount"), input: ProviderAuthRemoveMethodInput }),
]);
export const Command = Schema.Struct({
  action: Schema.Literal("providerSettings"),
  request: Request,
});

export function make({ environmentId, registry, server }: Clients, primary: EnvironmentId) {
  const current = server.configValueAtom(environmentId);
  const writable = server.updateProvider.permissionAtom(environmentId);
  const settings = server.updateSettings.permissionAtom(environmentId);
  const refresh = server.refreshProviders.permissionAtom(environmentId);
  const snapshot = Atom.make((get) => {
    const config = get(current);
    return (
      config &&
      describe(
        config,
        get(writable),
        get(settings) && config.environment.capabilities.projectProviderInstanceOverrides === true,
        get(refresh),
      )
    );
  });
  const act = Effect.fn("Armada.providers.act")(function* (req: typeof Request.Type) {
    const config = registry.get(current);
    if (!config) return { error: "Wait for this environment to connect." };
    switch (req.type) {
      case "observe":
      case "auth":
      case "installInfo":
        return {};
      case "refresh":
        yield* server.refreshProviders.run(registry, {
          environmentId,
          input: { instanceId: req.instanceId, fresh: true, refreshModels: true },
        });
        break;
      case "edit": {
        const op = mutation(config, req.edit);
        if ("error" in op) return op;
        const clear =
          op.operation === "upsert" &&
          req.edit.type === "enabled" &&
          !resolveProviderInstanceEnabled(op.instance) &&
          registry.get(settings) &&
          config.settings.textGenerationModelSelection.instanceId === op.instanceId;
        const next = yield* server.mutateProviderInstance.run(registry, {
          environmentId,
          input: {
            providerInstanceMutation: op,
            patch: clear
              ? {
                  textGenerationModelSelection:
                    DEFAULT_SERVER_SETTINGS.textGenerationModelSelection,
                }
              : {},
          },
        });
        const stored = next.providerInstances[op.instanceId];
        if (
          op.operation === "remove"
            ? stored !== undefined
            : !stored || providerInstanceFieldsDropped(op.instance, stored)
        )
          return { error: "The server did not save this setting. Check its version and policy." };
        return op.operation === "create" ? { created: op.instanceId } : {};
      }
      case "project": {
        if (!config.environment.capabilities.projectProviderInstanceOverrides)
          return { error: "This server does not support project overrides." };
        const projectSettingsOverrides = buildProviderInstanceOverridePatch(
          config.settings,
          [req.projectId],
          req.instanceId,
          req.enabled ?? undefined,
        );
        yield* server.updateSettings.run(registry, {
          environmentId,
          input: { patch: { projectSettingsOverrides } },
        });
        break;
      }
      case "update": {
        const live = config.providers.find((row) => row.instanceId === req.input.instanceId);
        if (!live?.versionAdvisory?.canUpdate) return { error: "No update available." };
        yield* server.updateProvider.run(registry, {
          environmentId,
          input: { ...req.input, provider: live.driver },
        });
        break;
      }
      case "install":
        yield* server.startProviderInstall.run(registry, { environmentId, input: req.input });
        break;
      case "uninstall":
        yield* server.removeProviderInstallation.run(registry, { environmentId, input: req.input });
        break;
      case "cancelInstall":
        yield* server.cancelProviderInstall.run(registry, { environmentId, input: req.input });
        break;
      case "start":
        yield* server.startProviderAuth.run(registry, {
          environmentId,
          input: {
            instanceId: req.input.instanceId,
            ...(req.input.methodId ? { methodId: req.input.methodId } : {}),
            callbackMode: environmentId === primary ? "server" : "client",
          },
        });
        break;
      case "respond":
        yield* server.respondProviderAuth.run(registry, { environmentId, input: req.input });
        break;
      case "complete":
        yield* server.completeProviderAuth.run(registry, { environmentId, input: req.input });
        break;
      case "cancel":
        yield* server.cancelProviderAuth.run(registry, { environmentId, input: req.input });
        break;
      case "logout":
        yield* server.logoutProviderAuth.run(registry, { environmentId, input: req.input });
        break;
      case "removeAccount":
        yield* server.removeProviderAuthMethod.run(registry, { environmentId, input: req.input });
        break;
    }
    return {};
  });

  return (id: number, request: typeof Request.Type) => {
    const reply = (data: object) => ({ type: "providerSettings", id, ...data });
    const failed = (error: unknown) =>
      Stream.make(
        reply({
          error:
            request.type === "complete" || request.type === "respond"
              ? "The provider did not accept the response. Try again."
              : (thrownErrorMessage(error) ?? "The provider request failed."),
        }),
      );
    switch (request.type) {
      case "observe":
        return AtomRegistry.toStream(registry, snapshot).pipe(
          Stream.filter((data) => data !== null),
          Stream.map((data) => reply({ data })),
          Stream.catch(failed),
        );
      case "installInfo":
        return AtomRegistry.toStreamResult(
          registry,
          server.providerInstallState({ environmentId, input: request.input }),
        ).pipe(
          Stream.map((install) => reply({ install })),
          Stream.catch(failed),
        );
      case "auth":
        return AtomRegistry.toStreamResult(
          registry,
          server.providerAuthState({ environmentId, input: request.input }),
        ).pipe(
          Stream.map((auth) => {
            const step = auth.interaction;
            if (step?.type !== "browser") return reply({ auth });
            const url = URL.parse(step.url);
            if (
              !url ||
              url.username ||
              url.password ||
              (url.protocol !== "http:" && url.protocol !== "https:")
            )
              return reply({ error: "This provider supplied an invalid sign-in link." });
            return reply({
              auth: { ...auth, interaction: { ...step, url: url.href, origin: url.origin } },
            });
          }),
          Stream.catch(failed),
        );
      default:
        return Stream.fromEffect(act(request)).pipe(Stream.map(reply), Stream.catch(failed));
    }
  };
}
