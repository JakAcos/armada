import {
  ANOTHER_ADDRESS,
  linkDestination,
  linkRequestInitialMachine,
  linkRequestTarget,
  rankMachinesByHint,
  type LinkableMachine,
  type LinkRequestItem,
} from "@t3tools/client-runtime/link-request";
import type { EnvironmentId, PeerLinkSummary } from "@t3tools/contracts";

import { isAllowedPeerOrigin } from "@t3tools/shared/hostClassification";

type Asked = Pick<LinkRequestItem, "environmentId" | "url" | "hint">;

export function address(input: string): string | undefined {
  const url = URL.parse(input.trim());
  if (
    !url ||
    !isAllowedPeerOrigin(url) ||
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    url.pathname !== "/"
  )
    return;
  return url.origin;
}

export function destinations(
  asked: Asked,
  machines: ReadonlyArray<LinkableMachine>,
  links: ReadonlyArray<Pick<PeerLinkSummary, "environmentId" | "label" | "access" | "status">>,
  mayMint: (id: EnvironmentId) => boolean,
) {
  const fixed = asked.url !== undefined || asked.environmentId !== undefined;
  const selected = linkRequestInitialMachine(asked, machines);
  const choices = fixed
    ? [null]
    : [...rankMachinesByHint(machines, asked.hint).map((m) => m.environmentId), ANOTHER_ADDRESS];
  return choices.flatMap((choice) => {
    const target = linkRequestTarget(asked, machines, choice);
    if (target.kind === "none") return [];
    const machine = target.kind === "machine" ? target : undefined;
    const existing =
      machine &&
      links.find((l) => l.environmentId === machine.environmentId && l.status !== "expired");
    const origins = machine?.urls.flatMap((value) => address(value) ?? []) ?? [];
    const known = machines.some((m) => m.environmentId === machine?.environmentId);
    const preset = asked.url === undefined ? undefined : address(linkDestination(asked.url));
    if (asked.url !== undefined && preset === undefined) return [];
    return [
      {
        id: machine?.environmentId ?? ANOTHER_ADDRESS,
        environmentId: machine?.environmentId,
        initial: fixed || choice === selected,
        name:
          known && machine
            ? machine.label
            : (existing?.label ?? preset ?? machine?.environmentId ?? "Another address"),
        origins,
        preset,
        access: existing?.access,
        mint: machine !== undefined && origins.length > 0 && mayMint(machine.environmentId),
      },
    ];
  });
}

export type Destination = ReturnType<typeof destinations>[number];

// The same machine name can resolve differently after reconnect. Never send a code to a changed route.
export function confirmedTarget(
  target: Destination,
  confirmation: {
    readonly origins: readonly string[];
    readonly address?: string;
  },
) {
  if (
    target.origins.length !== confirmation.origins.length ||
    target.origins.some((url, i) => url !== confirmation.origins[i])
  )
    return;
  if (target.origins.length > 0) return target.origins;
  const origin = address(confirmation.address ?? "");
  return origin && (!target.preset || origin === target.preset) ? [origin] : undefined;
}
