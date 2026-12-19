import {
  isReasoningSelect,
  selectableProviderOptionChoices,
} from "@t3tools/client-runtime/model-traits";
import {
  createProviderWorkspaceSnapshotRefreshAtomFamily,
  dedupeSlashMenuItems,
  getProviderSkillsForSlashMenu,
  getProviderSlashCommandsForSlashMenu,
  isProviderWorkspaceSnapshotScanning,
  providerSkillHasFile,
  resolveProvidersForCwd,
  resolveProviderSkillsForCwd,
  resolveProviderSlashCommandsForCwd,
} from "@t3tools/client-runtime/providerSkills";
import { ModelSelection, type ServerProvider, TrimmedNonEmptyString } from "@t3tools/contracts";
import {
  getProviderModelCapabilities,
  getProviderOptionCurrentValue,
  getProviderOptionDescriptors,
  withImplicitFastModeDefault,
} from "@t3tools/shared/model";
import * as Schema from "effect/Schema";
import { Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";

export const Command = Schema.Struct({
  action: Schema.Literal("catalog"),
  cwd: TrimmedNonEmptyString,
  modelSelection: ModelSelection,
});

export function modelSummaries(provider: ServerProvider) {
  return provider.models.map(({ slug, name, isDefault }) => ({ slug, name, isDefault }));
}

function modelOptions(provider: ServerProvider, selection: ModelSelection) {
  const caps = getProviderModelCapabilities(provider.models, selection.model, provider.driver);
  return { caps, selections: withImplicitFastModeDefault(caps, selection.options) };
}

export function forSend(
  providers: readonly ServerProvider[],
  selection: ModelSelection,
  cwd?: string,
) {
  const provider = resolveProvidersForCwd(providers, cwd).find(
    (p) => p.instanceId === selection.instanceId,
  );
  if (!provider) return selection;
  const { selections } = modelOptions(provider, selection);
  return !selections || selections === selection.options
    ? selection
    : { ...selection, options: selections };
}

function traits(provider: ServerProvider, selection: ModelSelection) {
  return getProviderOptionDescriptors(modelOptions(provider, selection))
    .map((descriptor) => ({
      id: descriptor.id,
      name: descriptor.label,
      description: descriptor.description,
      mode: descriptor.role === "mode",
      reasoning: isReasoningSelect(descriptor),
      value: getProviderOptionCurrentValue(descriptor, selection),
      choices:
        descriptor.type === "boolean"
          ? [
              { id: false, label: "Off" },
              { id: true, label: "On" },
            ]
          : selectableProviderOptionChoices(descriptor),
    }))
    .filter((trait) => trait.choices.length > 0);
}

function slashMenu(provider: ServerProvider, cwd: string) {
  const skills = resolveProviderSkillsForCwd(provider, cwd);
  const commands = getProviderSlashCommandsForSlashMenu(
    resolveProviderSlashCommandsForCwd(provider, cwd),
    skills,
    provider.driver,
  );
  return dedupeSlashMenuItems([
    ...commands.map((command) => ({ type: "provider-slash-command", command })),
    ...getProviderSkillsForSlashMenu(skills, true).map((skill) => ({ type: "skill", skill })),
  ]).map((item) =>
    "skill" in item
      ? {
          insert: "$" + item.skill.name,
          local: providerSkillHasFile(item.skill),
          description: item.skill.shortDescription ?? item.skill.description,
        }
      : {
          insert: "/" + item.command.name,
          description: item.command.description ?? item.command.input?.hint,
        },
  );
}

export function summarize(
  providers: readonly ServerProvider[],
  { cwd, modelSelection }: typeof Command.Type,
) {
  const resolved = resolveProvidersForCwd(providers, cwd);
  const current = resolved.find((p) => p.instanceId === modelSelection.instanceId && p.enabled);
  return {
    models: Object.fromEntries(
      resolved
        .filter((p, i) => p.models !== providers[i]?.models)
        .map((p) => [p.instanceId, modelSummaries(p)]),
    ),
    traits: current ? traits(current, modelSelection) : [],
    commands: current ? slashMenu(current, cwd) : [],
  };
}

export function make({ server, registry, environmentId }: Clients) {
  const workspace = createProviderWorkspaceSnapshotRefreshAtomFamily({
    providers: server.providersValueAtom,
    refreshProviders: server.refreshProviders,
  });
  return (id: number, request: typeof Command.Type) => {
    const scan = workspace({
      environmentId,
      instanceId: request.modelSelection.instanceId,
      cwd: request.cwd,
    });
    return AtomRegistry.toStream(
      registry,
      Atom.make((get) => ({
        type: "catalog",
        id,
        scanning: isProviderWorkspaceSnapshotScanning(get(scan)),
        ...summarize(get(server.providersValueAtom(environmentId)) ?? [], request),
      })),
    );
  };
}
