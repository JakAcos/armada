import type { PreviewEvent, PreviewListResult, PreviewSessionSnapshot } from "@t3tools/contracts";
import { AsyncResult, Atom } from "effect/reactivity";
import { parseScopedThreadKey } from "../environment/scoped.ts";
import type { createPreviewEnvironmentAtoms } from "./preview.ts";
export interface ServerBrowserTabs {
  readonly tabs: ReadonlyArray<PreviewSessionSnapshot>;
  readonly loaded: boolean;
}

const sameServerBrowserTabs = (previous: ServerBrowserTabs, next: ServerBrowserTabs) =>
  previous.loaded === next.loaded &&
  previous.tabs.length === next.tabs.length &&
  previous.tabs.every((tab, index) => tab === next.tabs[index]);

interface ThreadPreviewTabs {
  readonly serverEpoch: string | null;
  readonly revision: number;
  readonly sessions: ReadonlyArray<PreviewSessionSnapshot>;
  readonly listed: boolean;
}

const EMPTY_TABS: ThreadPreviewTabs = {
  serverEpoch: null,
  revision: 0,
  sessions: [],
  listed: false,
};
const emptyTabsAtom = Atom.make(EMPTY_TABS).pipe(Atom.withLabel("server-browser-tabs:empty"));

const MAX_REPLAY_EVENTS = 200;

function applyEvent(current: ThreadPreviewTabs, event: PreviewEvent): ThreadPreviewTabs {
  if (event.revision <= current.revision) return current;
  const index = current.sessions.findIndex((session) => session.tabId === event.tabId);
  const sessions = [...current.sessions];
  if (event.type === "closed") {
    if (index !== -1) sessions.splice(index, 1);
  } else if (event.type === "failed") {
    const existing = sessions[index];
    if (existing) {
      sessions[index] = {
        ...existing,
        navStatus: {
          _tag: "LoadFailed",
          url: event.url,
          title: event.title,
          code: event.code,
          description: event.description,
        },
        canGoBack: event.canGoBack ?? existing.canGoBack,
        canGoForward: event.canGoForward ?? existing.canGoForward,
        updatedAt: event.createdAt,
      };
    }
  } else {
    sessions[index === -1 ? sessions.length : index] = event.snapshot;
  }
  return { ...current, serverEpoch: event.serverEpoch, revision: event.revision, sessions };
}

const PREVIEW_TABS_IDLE_TTL_MS = 5 * 60_000;

export function createServerBrowserTabsAtom(
  previewEnvironment: ReturnType<typeof createPreviewEnvironmentAtoms>,
) {
  const threadPreviewTabsAtom = Atom.family((threadKey: string) => {
    const ref = parseScopedThreadKey(threadKey);
    if (ref === null) return emptyTabsAtom;
    const listAtom = previewEnvironment.list({
      environmentId: ref.environmentId,
      input: { threadId: ref.threadId },
    });
    const eventsAtom = previewEnvironment.events({ environmentId: ref.environmentId, input: {} });
    return Atom.make((get) => {
      let disposed = false;
      let sawLiveList = false;
      let state = EMPTY_TABS;
      // Lists can land after events they predate; replay newer events on each list.
      let list: PreviewListResult | null = null;
      let events: ReadonlyArray<PreviewEvent> = [];
      const publish = (next: ThreadPreviewTabs) => {
        if (next === state) return;
        state = next;
        get.setSelf(next);
      };
      const applyList = (result: PreviewListResult) => {
        if (list?.serverEpoch === result.serverEpoch && result.revision < list.revision) return;
        list = result;
        events = events.filter(
          (event) => event.serverEpoch === result.serverEpoch && event.revision > result.revision,
        );
        return events.reduce<ThreadPreviewTabs>(applyEvent, { ...result, listed: true });
      };
      get.addFinalizer(() => {
        disposed = true;
      });
      get.subscribe(listAtom, (result) => {
        if (!AsyncResult.isSuccess(result)) return;
        sawLiveList = true;
        const next = applyList(result.value);
        if (next) publish(next);
      });
      get.subscribe(eventsAtom, (result) => {
        if (!AsyncResult.isSuccess(result) || result.value.threadId !== ref.threadId) return;
        const event = result.value;
        if (list?.serverEpoch === event.serverEpoch && event.revision <= list.revision) return;
        events = [...events.slice(1 - MAX_REPLAY_EVENTS), event];
        // A restarted server resets revisions; only a fresh list is authoritative.
        if (state.serverEpoch !== null && event.serverEpoch !== state.serverEpoch) {
          get.refresh(listAtom);
          return;
        }
        publish(applyEvent(state, event));
      });
      get.mount(listAtom);
      get.mount(eventsAtom);
      const cached = get.once(listAtom);
      if (AsyncResult.isSuccess(cached)) state = applyList(cached.value) ?? state;
      if (!sawLiveList && !AsyncResult.isInitial(cached) && !cached.waiting) {
        queueMicrotask(() => {
          if (disposed || sawLiveList) return;
          const current = get.once(listAtom);
          if (!AsyncResult.isInitial(current) && !current.waiting) get.refresh(listAtom);
        });
      }
      return state;
    }).pipe(
      Atom.setIdleTTL(PREVIEW_TABS_IDLE_TTL_MS),
      Atom.withLabel(`mobile-preview-tabs:${threadKey}`),
    );
  });

  // A list or event that leaves the thread's server tabs as they were notifies no one, so the
  // thread screen does not re-render each time it reads the list again.
  return Atom.family((threadKey: string) =>
    Atom.make((get): ServerBrowserTabs => {
      const tabs = get(threadPreviewTabsAtom(threadKey));
      return {
        tabs: tabs.sessions.filter((session) => session.runtime === "server"),
        loaded: tabs.listed,
      };
    }).pipe(Atom.withEquality(sameServerBrowserTabs), Atom.setIdleTTL(1_000)),
  );
}
