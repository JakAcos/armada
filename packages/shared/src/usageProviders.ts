import {
  PROVIDER_DISPLAY_NAMES,
  ProviderDriverKind,
  type UsageProviderKind,
} from "@t3tools/contracts";

/** Usage providers in display order, with their names and the driver that reports them. */
export const USAGE_PROVIDERS = {
  codex: { label: "Codex", driverKind: ProviderDriverKind.make("codex") },
  claude: { label: "Claude Code", driverKind: ProviderDriverKind.make("claudeAgent") },
  grok: {
    label: PROVIDER_DISPLAY_NAMES[ProviderDriverKind.make("grok")] ?? "Grok",
    driverKind: ProviderDriverKind.make("grok"),
  },
  cursor: {
    label: PROVIDER_DISPLAY_NAMES[ProviderDriverKind.make("cursor")] ?? "Grok Build",
    driverKind: ProviderDriverKind.make("cursor"),
  },
  opencode: { label: "OpenCode", driverKind: ProviderDriverKind.make("opencode") },
  antigravity: { label: "Antigravity", driverKind: ProviderDriverKind.make("antigravity") },
  pi: { label: "Pi", driverKind: ProviderDriverKind.make("pi") },
  muse: { label: "Muse Code", driverKind: ProviderDriverKind.make("muse") },
} satisfies Record<
  UsageProviderKind,
  { readonly label: string; readonly driverKind: ProviderDriverKind }
>;

export const USAGE_PROVIDER_ORDER = Object.keys(USAGE_PROVIDERS) as UsageProviderKind[];

interface ProviderAmounts {
  readonly provider: UsageProviderKind;
  readonly costUsd: number;
  readonly totalTokens: number;
}

export function providersWithUsage(
  totals: readonly ProviderAmounts[],
): readonly UsageProviderKind[] {
  const active = new Set(
    totals
      .filter((entry) => entry.totalTokens > 0 || entry.costUsd > 0)
      .map((entry) => entry.provider),
  );
  return USAGE_PROVIDER_ORDER.filter((provider) => active.has(provider));
}

export function rankProvidersByMetric(
  providers: readonly UsageProviderKind[],
  totals: readonly ProviderAmounts[],
  metric: "cost" | "tokens",
): readonly UsageProviderKind[] {
  const field = metric === "cost" ? "costUsd" : "totalTokens";
  const value = (provider: UsageProviderKind) =>
    totals.find((entry) => entry.provider === provider)?.[field] ?? 0;
  return [...providers].sort((left, right) => value(right) - value(left));
}
