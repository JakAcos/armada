import type { UsageProviderKind } from "@t3tools/contracts";
import { USAGE_PROVIDERS } from "@t3tools/shared/usageProviders";

export const PROVIDER_PRESENTATION = {
  codex: { ...USAGE_PROVIDERS.codex, color: "var(--contrast-foreground)" },
  claude: { ...USAGE_PROVIDERS.claude, color: "#d97757" },
  grok: {
    ...USAGE_PROVIDERS.grok,
    color: "color-mix(in oklab, var(--contrast-foreground) 72%, var(--background))",
  },
  cursor: { ...USAGE_PROVIDERS.cursor, color: "#8b8b8b" },
  opencode: { ...USAGE_PROVIDERS.opencode, color: "#5b9bbd" },
  antigravity: { ...USAGE_PROVIDERS.antigravity, color: "#8c7bd1" },
  pi: { ...USAGE_PROVIDERS.pi, color: "#4d9f8a" },
  muse: { ...USAGE_PROVIDERS.muse, color: "#0866ff" },
} satisfies Record<UsageProviderKind, { readonly color: string }>;
