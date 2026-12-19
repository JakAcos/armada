import { providerClients } from "@t3tools/client-runtime/provider-clients";
import {
  deriveAvailableInstanceId,
  deriveInstanceId,
} from "@t3tools/client-runtime/provider-instance-ids";
import {
  deriveProviderSettingsFields,
  nextProviderConfigWithFieldValue,
  readProviderConfigBoolean,
  readProviderConfigString,
  readSelectValue,
  type ProviderSettingsFieldModel,
} from "@t3tools/client-runtime/provider-settings";
import {
  normalizeProviderAccentColor,
  resolveProviderInstanceDisplayName,
} from "@t3tools/client-runtime/state/provider-instance-display";
import {
  defaultInstanceIdForDriver,
  isManagedDriverAllowed,
  isSecretReference,
  ProviderDriverKind,
  ProviderInstanceEnvironmentVariableName,
  ProviderInstanceId,
  providerInstanceConfigEnabledFlag,
  resolveProviderInstanceEnabled,
  TrimmedNonEmptyString,
  type ManagedPolicySummary,
  type ProviderInstanceConfig,
  type ProviderInstanceMutation,
  type ServerConfig,
  type ServerProvider,
} from "@t3tools/contracts";
import * as Schema from "effect/Schema";

const isInstanceId = Schema.is(ProviderInstanceId);
const target = { instanceId: ProviderInstanceId, driver: ProviderDriverKind };
const value = Schema.String.check(Schema.isMaxLength(65_536));
export const Edit = Schema.Union([
  Schema.Struct({
    type: Schema.Literal("create"),
    driver: ProviderDriverKind,
    label: TrimmedNonEmptyString,
  }),
  Schema.Struct({ type: Schema.Literal("remove"), ...target }),
  Schema.Struct({ type: Schema.Literal("enabled"), ...target, enabled: Schema.Boolean }),
  Schema.Struct({ type: Schema.Literal("usage"), ...target, allowed: Schema.Boolean }),
  Schema.Struct({ type: Schema.Literals(["rename", "accent"]), ...target, value }),
  Schema.Struct({
    type: Schema.Literal("field"),
    ...target,
    key: TrimmedNonEmptyString,
    value: Schema.Union([value, Schema.Boolean]),
  }),
  Schema.Struct({
    type: Schema.Literal("variable"),
    ...target,
    key: ProviderInstanceEnvironmentVariableName,
    value: Schema.NullOr(value),
    sensitive: Schema.Boolean,
  }),
]);
type Edit = typeof Edit.Type;
type Config = Pick<ServerConfig, "providers" | "settings" | "managedPolicy">;
type Mutation = ProviderInstanceMutation | { error: string };

function fieldValue(config: unknown, field: ProviderSettingsFieldModel) {
  switch (field.control) {
    case "switch":
      return readProviderConfigBoolean(config, field.key, field.defaultBooleanValue);
    case "select":
      return readSelectValue(config, field.key, field.options);
    default:
      return readProviderConfigString(config, field.key);
  }
}

function locks(policy: ManagedPolicySummary | undefined, driver: ProviderDriverKind) {
  const paths = policy?.limits?.providers?.lockedInstanceFields?.[driver] ?? [];
  return {
    allowed: isManagedDriverAllowed(policy, driver),
    wholeEnvironment: paths.includes("environment"),
    variable: (key: string) =>
      paths.includes("environment") || paths.includes("environment." + key),
    field: (key: string) => paths.includes("config." + key),
  };
}

function at(config: unknown, key: string) {
  return config !== null && typeof config === "object" && Object.hasOwn(config, key)
    ? (config as Record<string, unknown>)[key]
    : undefined;
}

export function editableFields(instance: ProviderInstanceConfig, policy?: ManagedPolicySummary) {
  const { driver, config } = instance;
  const managed = locks(policy, driver);
  const definition = providerClients.get(driver);
  const fields = definition ? deriveProviderSettingsFields(definition, config ?? {}) : [];
  return {
    allowed: managed.allowed,
    wholeEnvironment: managed.wholeEnvironment,
    fields: fields.map((field) => {
      const { key, control, label, description, placeholder, options } = field;
      const current = at(config, key);
      const secret =
        field.secret === true ||
        field.acceptsSecretReference === true ||
        control === "password" ||
        isSecretReference(current);
      return {
        key,
        control,
        label,
        description,
        placeholder,
        options,
        secret,
        configured: current !== undefined && current !== "" && current !== null,
        locked: managed.field(key),
        value: secret ? undefined : fieldValue(config, field),
      };
    }),
    variables: (instance.environment ?? []).map((row) => {
      const secret = row.sensitive || row.valueRedacted === true || typeof row.value !== "string";
      return {
        key: row.name,
        locked: managed.variable(row.name),
        secret,
        value: secret ? undefined : row.value,
      };
    }),
  };
}

export function describe(
  config: Config,
  writable: boolean,
  projectAccess: boolean,
  refresh: boolean,
) {
  const { settings, managedPolicy, providers } = config;
  const instances = settings.providerInstances;
  const reported = new Map(providers.map((row) => [row.instanceId, row]));
  const drivers = providerClients.definitions.filter(
    ({ driverKind }) =>
      driverKind !== "cursor" || reported.has(defaultInstanceIdForDriver(driverKind)),
  );
  const ids = new Set([...reported.keys(), ...Object.keys(instances).filter(isInstanceId)]);
  return {
    writable,
    projectAccess,
    refresh,
    organization: managedPolicy?.organization,
    drivers: drivers
      .filter((d) => isManagedDriverAllowed(managedPolicy, d.driverKind))
      .map(({ driverKind, label }) => ({ id: driverKind, label })),
    entries: [...ids].flatMap((id) => {
      const explicit = instances[id];
      const live = reported.get(id);
      const driver = explicit?.driver ?? live?.driver;
      if (!driver) return [];
      const instance = explicit ?? { driver };
      const definition = providerClients.get(driver);
      const isDefault =
        definition?.hasDefaultInstance !== false && defaultInstanceIdForDriver(driver) === id;
      const editable = definition !== undefined || explicit !== undefined;
      const name = resolveProviderInstanceDisplayName({
        instanceId: id,
        driver,
        displayName: instance.displayName ?? live?.displayName,
      });
      return [
        {
          id,
          driver,
          name,
          label: instance.displayName,
          color: instance.accentColor,
          driverName: definition?.label ?? driver,
          editable,
          isDefault,
          changed: explicit !== undefined,
          usage: instance.usageAccess,
          enabled: editable ? resolveProviderInstanceEnabled(instance) : live?.enabled === true,
          ...report(live),
          ...editableFields(instance, managedPolicy),
        },
      ];
    }),
  };
}

function report(live: ServerProvider | undefined) {
  return {
    installed: live?.installed === true,
    version: live?.installedVersion ?? live?.version ?? undefined,
    status: live?.status ?? "disabled",
    message: live?.unavailableReason ?? live?.message,
    account: live?.auth.email ?? live?.auth.label,
    auth: live?.auth.status,
    canLogout: live?.auth.canLogout ?? live?.setup?.canAuthenticate ?? false,
    canAuth: live?.setup?.canAuthenticate === true,
    canInstall: live?.setup?.canInstall === true,
    canUpdate: live?.versionAdvisory?.canUpdate === true,
    latest: live?.versionAdvisory?.latestVersion ?? undefined,
    updating: live?.updateState?.status === "queued" || live?.updateState?.status === "running",
    updateMessage: live?.updateState?.message ?? undefined,
    modelCount: live?.models.length ?? 0,
  };
}

const managedError = { error: "Your organization manages this setting." };
const stale = { error: "This provider changed. Reopen its settings and try again." };

export function mutation(config: Config, request: Edit): Mutation {
  const { settings, providers, managedPolicy } = config;
  const { driver } = request;
  const definition = providerClients.get(driver);
  const managed = locks(managedPolicy, driver);
  const instances = settings.providerInstances;
  if (request.type === "create") {
    if (!definition || !managed.allowed) return managedError;
    const existing = new Set([...Object.keys(instances), ...providers.map((p) => p.instanceId)]);
    const slug = deriveAvailableInstanceId(
      (label) => deriveInstanceId(driver, label),
      request.label,
      existing,
    );
    if (!isInstanceId(slug)) return { error: "Include a letter or digit in the name." };
    return {
      operation: "create",
      instanceId: slug,
      instance: { driver, displayName: request.label, enabled: false },
    };
  }
  const { instanceId } = request;
  const known = instances[instanceId];
  if (
    known?.driver !== undefined
      ? known.driver !== driver
      : !definition ||
        instanceId !== defaultInstanceIdForDriver(driver) ||
        !providers.some((p) => p.instanceId === instanceId && p.driver === driver)
  )
    return stale;
  const instance: ProviderInstanceConfig = known ?? { driver };
  const save = (next: ProviderInstanceConfig): Mutation => ({
    operation: "upsert",
    instanceId,
    instance: next,
  });
  switch (request.type) {
    case "remove":
      return known ? { operation: "remove", instanceId } : stale;
    case "enabled": {
      if (request.enabled && !managed.allowed) return managedError;
      const current = instance.config;
      if (
        providerInstanceConfigEnabledFlag(current) === false &&
        request.enabled &&
        typeof current === "object"
      ) {
        if (managed.field("enabled")) return managedError;
        return save({ ...instance, enabled: true, config: { ...current, enabled: true } });
      }
      return save({ ...instance, enabled: request.enabled });
    }
    case "usage":
      return save({ ...instance, usageAccess: request.allowed ? "allowed" : "denied" });
    case "rename":
      return save({ ...instance, displayName: request.value.trim() || undefined });
    case "accent": {
      const accentColor = normalizeProviderAccentColor(request.value);
      if (request.value.trim() && !accentColor)
        return { error: "Enter a six-digit hex color, for example #4466CC." };
      return save({ ...instance, accentColor });
    }
    case "field": {
      const { key, value } = request;
      if (managed.field(key)) return managedError;
      const field =
        definition &&
        deriveProviderSettingsFields(definition, instance.config ?? {}).find((f) => f.key === key);
      if (!field || (field.control === "switch") !== (typeof value === "boolean")) return stale;
      if (field.control === "select" && !field.options?.some((o) => o.value === value))
        return stale;
      const stored = field.control === "select" && field.options?.[0]?.value === value ? "" : value;
      if (
        typeof stored === "string" &&
        !(field.clearWhenEmpty === "omit" && !stored.trim()) &&
        field.accepts?.(stored) === false
      )
        return { error: "Enter a valid value for " + field.label + "." };
      const { config: previous, ...rest } = instance;
      const next = nextProviderConfigWithFieldValue(previous, field, stored);
      return save(next ? { ...rest, config: next } : rest);
    }
    case "variable": {
      if (managed.variable(request.key)) return managedError;
      const environment = (instance.environment ?? []).filter((row) => row.name !== request.key);
      if (request.value !== null)
        environment.push({ name: request.key, value: request.value, sensitive: request.sensitive });
      return save({ ...instance, environment });
    }
  }
}
