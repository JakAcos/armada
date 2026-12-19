import { useAtomValue } from "@effect/atom-react";
import { scopedThreadKey } from "@t3tools/client-runtime/environment";
import { PREVIEW_STREAM_BASE_PATH } from "@t3tools/client-runtime/preview/server-browser-stream";
import { createPreviewEnvironmentAtoms } from "@t3tools/client-runtime/state/preview";
import { resolveDeviceHubAccess } from "@t3tools/client-runtime/state/deviceHubAccess";
import type { EnvironmentId, ThreadId } from "@t3tools/contracts";
import {
  createServerBrowserTabsAtom,
  type ServerBrowserTabs,
} from "@t3tools/client-runtime/state/serverBrowserTabs";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import { Atom } from "effect/reactivity";

import { connectionAtomRuntime } from "../connection/runtime";
import { appAtomRegistry } from "./atom-registry";
import { useEnvironmentQuery } from "./query";
import { environmentSession, usePreparedConnection } from "./session";

export const previewEnvironment = createPreviewEnvironmentAtoms(connectionAtomRuntime);

export const serverBrowserTabsAtom = createServerBrowserTabsAtom(previewEnvironment);
const emptyServerBrowserTabsAtom = Atom.make<ServerBrowserTabs>({ tabs: [], loaded: false });
const serverBrowserTabCountAtom = Atom.family((threadKey: string) =>
  Atom.make((get) => get(serverBrowserTabsAtom(threadKey)).tabs.length),
);
const noServerBrowserTabsAtom = Atom.make(0);

export function useThreadServerBrowserTabs(input: {
  readonly environmentId: EnvironmentId;
  readonly threadId: ThreadId;
  readonly enabled: boolean;
}): ServerBrowserTabs {
  return useAtomValue(
    input.enabled
      ? serverBrowserTabsAtom(
          scopedThreadKey({ environmentId: input.environmentId, threadId: input.threadId }),
        )
      : emptyServerBrowserTabsAtom,
  );
}

/** How many server browser tabs the thread has, for screens that only show the count. */
export function useThreadServerBrowserTabCount(input: {
  readonly environmentId: EnvironmentId;
  readonly threadId: ThreadId;
  readonly enabled: boolean;
}): number {
  return useAtomValue(
    input.enabled
      ? serverBrowserTabCountAtom(
          scopedThreadKey({ environmentId: input.environmentId, threadId: input.threadId }),
        )
      : noServerBrowserTabsAtom,
  );
}

// The earliest time the next access request may go out.
const previewStreamNotBeforeAtom = Atom.family((environmentId: EnvironmentId) =>
  Atom.make(0).pipe(Atom.withLabel(`mobile-preview-stream-retry:${environmentId}`)),
);

const previewStreamAccessAtom = Atom.family((environmentId: EnvironmentId) =>
  connectionAtomRuntime
    .atom((get) => {
      const prepared = Option.getOrNull(
        get(environmentSession.preparedConnectionValueAtom(environmentId)),
      );
      const notBefore = get(previewStreamNotBeforeAtom(environmentId));
      if (prepared === null) return Effect.never;
      const resolve = resolveDeviceHubAccess({ prepared, hubBasePath: PREVIEW_STREAM_BASE_PATH });
      // A recompute interrupts the wait, so only the newest retry resolves.
      const wait = notBefore - Date.now();
      return wait > 0 ? Effect.andThen(Effect.sleep(wait), resolve) : resolve;
    })
    .pipe(Atom.setIdleTTL(60_000), Atom.withLabel(`mobile-preview-stream-access:${environmentId}`)),
);

/** Resolves fresh stream access once `delayMs` has passed. */
function retryPreviewStreamAccess(environmentId: EnvironmentId, delayMs: number) {
  appAtomRegistry.set(previewStreamNotBeforeAtom(environmentId), Date.now() + delayMs);
}

export function usePreviewStreamAccess(environmentId: EnvironmentId) {
  const prepared = usePreparedConnection(environmentId);
  const query = useEnvironmentQuery(previewStreamAccessAtom(environmentId));
  const access = query.data && query.error === null && Option.isSome(prepared) ? query.data : null;
  return {
    access,
    error: query.error,
    refresh: query.refresh,
    retryAfter: (delayMs: number) => retryPreviewStreamAccess(environmentId, delayMs),
  };
}
