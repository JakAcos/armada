import {
  isProviderCheckoutInvestigationCapable,
  isProviderTextGenerationCapable,
  type ProviderInstanceId,
  type ServerProvider,
  type ServerProviderModel,
  type ServerSettings,
} from "@t3tools/contracts";
import { readCustomModelEntries } from "./model.ts";

/** The settings whose value is a model. */
export type ModelSettingKey =
  | "defaultModelSelection"
  | "textGenerationModelSelection"
  | "sourceControlWriterModelSelection"
  | "reviewGuideModelSelection";

/**
 * The provider snapshots a model setting offers. Text settings need a provider that can write
 * text, and a text generator with the same id stands in for it; review guides also need an agent
 * that investigates the checkout.
 */
export function modelSettingProviders(
  key: ModelSettingKey,
  providers: ReadonlyArray<ServerProvider>,
  settings: Pick<ServerSettings, "textGenerators">,
): ReadonlyArray<ServerProvider> {
  if (key === "defaultModelSelection") return providers;
  return providers.filter(
    (provider) =>
      isProviderTextGenerationCapable(provider) &&
      !Object.hasOwn(settings.textGenerators, provider.instanceId) &&
      (key !== "reviewGuideModelSelection" || isProviderCheckoutInvestigationCapable(provider)),
  );
}

/** Whether a model setting offers this model of an offered provider. */
export function offersModel(
  key: ModelSettingKey,
  model: Pick<ServerProviderModel, "supportsTextGeneration">,
): boolean {
  return key === "defaultModelSelection" || model.supportsTextGeneration !== false;
}

/** Hidden models stay out of new choices; custom models stay visible even when listed as hidden. */
export function isModelHidden(
  settings: Pick<ServerSettings, "providerInstances" | "providerModelPreferences">,
  instanceId: ProviderInstanceId,
  model: string,
): boolean {
  const config = settings.providerInstances[instanceId]?.config as
    | { customModels?: unknown }
    | undefined;
  return (
    settings.providerModelPreferences?.[instanceId]?.hiddenModels?.includes(model) === true &&
    !readCustomModelEntries(config?.customModels).some((entry) => entry.slug === model)
  );
}
