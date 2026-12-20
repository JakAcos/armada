import { runAtomCommand } from "@t3tools/client-runtime/state/runtime";
import { refreshUsageLimits, usageSummaryInput } from "@t3tools/client-runtime/state/usage";
import {
  resolveUsageAccess,
  unansweredUsageAccessRequests,
} from "@t3tools/client-runtime/state/usage-access";
import { usageProgress } from "@t3tools/client-runtime/state/usage-progress";
import {
  type EnvironmentId,
  PROVIDER_DISPLAY_NAMES,
  type ServerConfig,
  USAGE_CONTRACT_VERSION,
  type UsageProviderKind,
  type UsageSummary,
  type UsageSummaryInput,
} from "@t3tools/contracts";
import {
  enumerateDays,
  enumerateHourStarts,
  formatCount,
  formatDateTimeShort,
  formatDayShort,
  formatHourShort,
  formatPercent,
  formatTokens,
  formatUsd,
  makeWindow,
} from "@t3tools/shared/usageFormat";
import {
  formatCacheSavings,
  formatUsageContractMismatch,
  usageSourceMessages,
} from "@t3tools/shared/usageFormatCopy";
import {
  collectLimitAccounts,
  collectLimitPools,
  displayLimitWindows,
  type LimitPace,
  type LimitPresentations,
} from "@t3tools/shared/usageLimits";
import {
  collectLimitNotices,
  cursorUsageWindowDetails,
  formatDuration,
  formatResetsIn,
} from "@t3tools/shared/usageLimitsCopy";
import {
  isModelCostUnknown,
  mergeUsage,
  modelShare,
  sortModelsByTokens,
  type MergedUsage,
} from "@t3tools/shared/usageMerge";
import {
  USAGE_PROVIDERS,
  providersWithUsage,
  rankProvidersByMetric,
} from "@t3tools/shared/usageProviders";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { AsyncResult, Atom, AtomRegistry } from "effect/reactivity";
import { mSource } from "gt-i18n";
import type { Clients } from "./clients.ts";

export const Command = Schema.Struct({
  action: Schema.Literal("usage"),
  request: Schema.Struct({ days: Schema.Literals([1, 7, 30, 90]) }),
});

type Metric = "cost" | "tokens";

const PACE: Record<LimitPace, string> = {
  ahead: "Ahead of pace",
  on: "On pace",
  under: "Under pace",
};

const hour12 = new Intl.DateTimeFormat(undefined, { hour: "numeric" }).resolvedOptions().hour12;

function windowLabel(window: UsageSummaryInput) {
  const { sinceTime, untilTime, timeZone } = window;
  return sinceTime !== undefined && untilTime !== undefined
    ? `${formatDateTimeShort(sinceTime, timeZone, hour12)} to ${formatDateTimeShort(untilTime, timeZone, hour12)}`
    : `${formatDayShort(window.sinceDay)} to ${formatDayShort(window.untilDay)}`;
}

const sessions = (count: number) => `${formatCount(count)} ${count === 1 ? "session" : "sessions"}`;

function metricView(merged: MergedUsage, active: readonly UsageProviderKind[], metric: Metric) {
  const models = metric === "tokens" ? sortModelsByTokens(merged.models) : merged.models;
  const amount = (entry: { costUsd: number; totalTokens: number }) =>
    metric === "tokens" ? entry.totalTokens : entry.costUsd;
  const peak = models.reduce((most, model) => Math.max(most, amount(model)), 0);
  return {
    total: metric === "cost" ? formatUsd(merged.costUsd) : formatTokens(merged.totalTokens),
    caption:
      metric === "cost" ? `${sessions(merged.sessions)} · API estimate` : sessions(merged.sessions),
    unpriced:
      metric === "cost" && merged.costQuality.unpricedShare > 0
        ? `API estimate excludes ${formatPercent(merged.costQuality.unpricedShare)} unpriced records.`
        : null,
    providers: rankProvidersByMetric(active, merged.providers, metric).map((provider) => {
      const totals = merged.providers.find((entry) => entry.provider === provider);
      const share = metric === "cost" ? (totals?.costShare ?? 0) : (totals?.tokenShare ?? 0);
      return {
        provider,
        label: USAGE_PROVIDERS[provider].label,
        sessions: sessions(totals?.sessions ?? 0),
        value:
          metric === "cost"
            ? formatUsd(totals?.costUsd ?? 0)
            : formatTokens(totals?.totalTokens ?? 0),
        detail:
          metric === "cost"
            ? `${formatPercent(share)} of cost · ${formatTokens(totals?.totalTokens ?? 0)} tokens`
            : `${formatPercent(share)} of tokens · ${formatUsd(totals?.costUsd ?? 0)}`,
      };
    }),
    models: models.map((model) => {
      const share = modelShare(model, metric);
      return {
        provider: model.provider,
        model: model.model,
        cost: isModelCostUnknown(model) ? "Unpriced" : formatUsd(model.costUsd),
        share: share === null ? "" : formatPercent(share),
        tokens: formatTokens(model.totalTokens),
        bar: peak > 0 ? amount(model) / peak : 0,
      };
    }),
  };
}

function chart(
  merged: MergedUsage,
  window: UsageSummaryInput,
  active: readonly UsageProviderKind[],
) {
  const hourly = window.resolution === "hour";
  const periods =
    hourly && window.sinceTime !== undefined && window.untilTime !== undefined
      ? enumerateHourStarts(window.sinceTime, window.untilTime)
      : enumerateDays(window.sinceDay, window.untilDay);
  const totals = new Map(
    (hourly ? merged.hourly : merged.daily).map((entry) => [
      "hourStart" in entry ? entry.hourStart : entry.day,
      entry,
    ]),
  );
  return {
    hourly,
    providers: active,
    columns: periods.map((period) => {
      const entry = totals.get(period);
      const byProvider = active.map((provider) => entry?.byProvider.get(provider));
      return {
        label: hourly ? formatHourShort(period, window.timeZone, hour12) : formatDayShort(period),
        cost: byProvider.map((value) => value?.costUsd ?? 0),
        tokens: byProvider.map((value) => value?.totalTokens ?? 0),
        costLabel: formatUsd(entry?.costUsd ?? 0),
        tokensLabel: formatTokens(entry?.totalTokens ?? 0),
      };
    }),
  };
}

function report(
  environmentId: EnvironmentId,
  config: ServerConfig | null,
  window: UsageSummaryInput,
  summary: UsageSummary,
  waiting: boolean,
) {
  const label = config?.environment.label ?? "This environment";
  const merged = mergeUsage([{ environmentId, label, summary }], USAGE_CONTRACT_VERSION);
  const active = providersWithUsage(merged.providers);
  const access = unansweredUsageAccessRequests({ canAnswer: true, summary, config });
  const notes = [
    ...usageSourceMessages(summary.sources),
    ...merged.contractMismatches.map((mismatch) => formatUsageContractMismatch(label, mismatch)),
    ...(access.length === 0
      ? []
      : [
          `Usage access is off for ${access
            .map((request) => USAGE_PROVIDERS[request.provider].label)
            .join(", ")}. Allow it in Providers to count their usage.`,
        ]),
  ];
  return {
    status: "ready",
    updating: usageProgress(
      [{ label, isConnected: true, isPending: waiting, error: null, summary }],
      { providerLabel: (provider) => USAGE_PROVIDERS[provider].label },
    ).label,
    notes,
    totals: [
      { label: "Processed tokens", value: formatTokens(merged.totalTokens) },
      { label: "Cached input", value: formatTokens(merged.cachedInputTokens) },
      { label: "Uncached input", value: formatTokens(merged.uncachedInputTokens) },
      { label: "Output", value: formatTokens(merged.outputTokens) },
      { label: "Cache savings", value: formatCacheSavings(merged.costQuality, mSource, "en-US") },
    ],
    cost: metricView(merged, active, "cost"),
    tokens: metricView(merged, active, "tokens"),
    chart: chart(merged, window, active),
  };
}

function limits(config: ServerConfig | null, now: number) {
  if (config === null) return { pools: [], notices: [] };
  const presentations: LimitPresentations = new Map([
    [
      config.environment.environmentId,
      { entry: { target: { label: config.environment.label } }, serverConfig: config },
    ],
  ]);
  const pools = collectLimitPools(collectLimitAccounts(presentations), now).map((pool) => ({
    driver: pool.driver,
    label: PROVIDER_DISPLAY_NAMES[pool.driver] ?? pool.driver,
    windows: displayLimitWindows(pool).map((window) => {
      const details =
        pool.driver === "cursor" ? cursorUsageWindowDetails(window.id, pool) : undefined;
      const single = window.members.length === 1 ? window.members[0] : undefined;
      const refill = window.resets.find((reset) => reset.at > now && reset.restoresPercent > 0);
      return {
        label: details?.label ?? window.label,
        remaining: window.remainingPercent / 100,
        elapsed: window.paceRemainingPercent === null ? null : window.paceRemainingPercent / 100,
        value: `${window.remainingPercent}% left`,
        pace: window.pace === null ? null : PACE[window.pace],
        resets: single
          ? formatResetsIn(single.window, now)
          : refill
            ? `+${refill.restoresPercent}% in ${formatDuration(refill.at - now)}`
            : null,
      };
    }),
  }));
  return { pools, notices: collectLimitNotices(presentations) };
}

/** One period of the selected environment's usage and its provider limits, while the view is open. */
export function make({ server, registry, environmentId, sessionState }: Clients) {
  const config = server.configValueAtom(environmentId);
  const modelFilter = server.usageModelFilterAtom(environmentId);
  const refreshLimits = server.refreshProviders.permissionAtom(environmentId);

  const usage = (window: UsageSummaryInput) =>
    Atom.make((get) => {
      const session = get(sessionState);
      if (session === null) return { status: "loading" };
      const access = resolveUsageAccess({
        connectionPhase: "connected",
        session,
        hasSessionError: false,
      });
      if (access.error !== null) return { status: "denied", message: access.error };
      const result = get(
        server.usageSummary({
          environmentId,
          input: usageSummaryInput(window, get(modelFilter)),
        }),
      );
      const summary = AsyncResult.getOrElse(result, () => null);
      if (summary !== null)
        return report(environmentId, get(config), window, summary, result.waiting);
      if (result._tag === "Failure")
        return { status: "failed", message: "This environment could not report usage." };
      return { status: "loading" };
    });

  // Limits come from the provider list; the server rereads them at most every few minutes.
  const refresh = Effect.promise(() =>
    refreshUsageLimits(
      environmentId,
      () =>
        runAtomCommand(
          registry,
          server.refreshProviders,
          { environmentId, input: { limitsOnly: true, fresh: false } },
          { reportFailure: false },
        ),
      true,
    ),
  );

  return (id: number, days: (typeof Command.Type)["request"]["days"]) => {
    const window = makeWindow(days, undefined, days === 1 ? "hour" : "day");
    const summary = usage(window);
    const view = Atom.make((get) => ({ usage: get(summary), config: get(config) }));
    return AtomRegistry.toStream(registry, view).pipe(
      Stream.merge(
        registry.get(refreshLimits) ? Stream.fromEffect(refresh).pipe(Stream.drain) : Stream.empty,
      ),
      Stream.mapEffect(({ usage, config }) =>
        Effect.map(DateTime.now, (now) => ({
          type: "usage",
          id,
          environment: config?.environment.label ?? null,
          window: windowLabel(window),
          usage,
          limits: limits(config, DateTime.toEpochMillis(now)),
        })),
      ),
      Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
    );
  };
}
