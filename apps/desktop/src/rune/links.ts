import {
  findPromptLinkProjects,
  findPromptLinkPullRequestThread,
  parseNewThreadLink,
  resolvePromptLinkModelSelection,
} from "@t3tools/client-runtime/prompt-links";
import {
  EnvironmentId,
  ThreadId,
  type OrchestrationV2ShellSnapshot,
  type ServerProvider,
} from "@t3tools/contracts";
import {
  parseThreadLinkPrompt,
  promptLinkAppPath,
  promptLinkDeepLink,
  type NewThreadLink,
} from "@t3tools/shared/promptLinks";
import { isWorkspaceBrowserPreviewPath } from "@t3tools/shared/filePreview";
import { isAbsolutePath } from "@t3tools/shared/path";
import {
  readPairingAppLink,
  readHostedPairingRequest,
  getPairingTokenFromUrl,
  resolveRemotePairingTarget,
} from "@t3tools/shared/remote";
import * as Schema from "effect/Schema";
import * as DateTime from "effect/DateTime";

const urlLimit = Schema.NonEmptyString.check(Schema.isMaxLength(65536));
export const Source = Schema.Union([
  Schema.Struct({ type: Schema.Literal("url"), url: urlLimit }),
  Schema.Struct({ type: Schema.Literal("file"), path: urlLimit }),
]);
type Snapshot = Pick<OrchestrationV2ShellSnapshot, "projects" | "threads">;

function resolveNew(
  link: NewThreadLink,
  state: Snapshot,
  providers: ReadonlyArray<ServerProvider>,
) {
  const repository = link.kind === "new" ? link.repository : link.pullRequest.repository;
  const projects = repository ? findPromptLinkProjects(state.projects, repository) : [];
  const selection =
    link.kind === "new" && link.provider
      ? resolvePromptLinkModelSelection(providers, { provider: link.provider, model: link.model })
      : undefined;
  const review = link.kind === "pull-request" ? link.pullRequest : undefined;
  const thread = review
    ? findPromptLinkPullRequestThread(
        state.threads.map((thread) => ({
          ...thread,
          updatedAt: DateTime.formatIso(thread.updatedAt),
        })),
        review,
      )
    : undefined;
  return {
    kind: "draft" as const,
    prompt: link.prompt,
    repository: repository?.url,
    projects: projects.map(({ id }) => id),
    review: review?.url,
    threadId: thread?.id,
    model: selection?.selection,
    fallback: selection === null || selection?.exact === false,
  };
}

const isEnvironment = Schema.is(EnvironmentId);
const isThread = Schema.is(ThreadId);

function readThread(path: string) {
  const [target, ...query] = path.split("?");
  const [, environmentId, threadId] = (target ?? "").split("/").map(decodeURIComponent);
  if (!isEnvironment(environmentId) || !isThread(threadId)) return null;
  const prompt = parseThreadLinkPrompt(query.join("?"));
  return prompt.ok
    ? { kind: "thread" as const, environmentId, threadId, prompt: prompt.value }
    : null;
}

export function threadUrl(environmentId: string, threadId: string) {
  return promptLinkDeepLink(
    "/" + encodeURIComponent(environmentId) + "/" + encodeURIComponent(threadId),
    "armada",
  );
}

export function inspect(
  source: typeof Source.Type,
  state: Snapshot,
  providers: ReadonlyArray<ServerProvider>,
) {
  if (source.type === "file")
    return previewDocument(source.path) ? { kind: "file" as const, path: source.path } : null;
  try {
    const value = source.url.replace(/^armada:/i, "t3code:");
    const url = new URL(value);
    if (url.username || url.password) return null;
    const pairingUrl =
      readPairingAppLink(value) ??
      ((url.protocol === "https:" || url.protocol === "http:") &&
      (readHostedPairingRequest(url) ||
        ((url.pathname === "/" || url.pathname === "/pair") && getPairingTokenFromUrl(url)))
        ? value
        : null);
    if (pairingUrl !== null) {
      const { httpBaseUrl } = resolveRemotePairingTarget({ pairingUrl });
      const server = new URL(httpBaseUrl);
      if (server.username || server.password) return null;
      return { kind: "pair" as const, origin: server.origin, pairingUrl };
    }
    const path = promptLinkAppPath(value);
    if (path !== null) {
      if (path !== "/new" && !path.startsWith("/new?")) return readThread(path);
      const parsed = parseNewThreadLink(url.search);
      return parsed.ok ? resolveNew(parsed.value, state, providers) : null;
    }
    if (url.protocol !== "http:" && url.protocol !== "https:") return null;
    return { kind: "web" as const, url: url.href, location: url.origin + url.pathname };
  } catch {
    return null;
  }
}

export const previewDocument = (path: string) =>
  isAbsolutePath(path) && !path.includes("\0") && isWorkspaceBrowserPreviewPath(path);
