import { scopedThreadKey } from "@t3tools/client-runtime/environment";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { createPreviewEnvironmentAtoms } from "@t3tools/client-runtime/state/preview";
import { createServerBrowserTabsAtom } from "@t3tools/client-runtime/state/serverBrowserTabs";
import { type EnvironmentId, type ThreadId, WS_METHODS } from "@t3tools/contracts";
import { resolveAssetUrl } from "@t3tools/client-runtime/state/assets";
import { mediaFileReference } from "@t3tools/client-runtime/media-reference";
import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import { previewDocument } from "./links.ts";
import { resolveAddressBarInput } from "@t3tools/shared/preview";
import * as Effect from "effect/Effect";
import * as Stream from "effect/Stream";
import * as Schema from "effect/Schema";
import { AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";
import type { Request } from "./browserInput.ts";
import { createViews } from "./browserStream.ts";
import * as Files from "./browserFiles.ts";

class AddressError extends Schema.TaggedError<AddressError>()("AddressError", {
  message: Schema.String,
}) {}
const address = (text: string) =>
  Effect.try({
    try: () => resolveAddressBarInput(text),
    catch: () => new AddressError({ message: "Enter a web address or search term." }),
  });
const error = (message: string) => ({ kind: "error" as const, message });

export function make(clients: Clients, primary: EnvironmentId) {
  const { runtime, registry, environmentId, watch } = clients;
  const preview = createPreviewEnvironmentAtoms(runtime);
  const sessions = createServerBrowserTabsAtom(preview);
  const { attach, views } = createViews(clients);
  const supported = AtomRegistry.toStream(
    registry,
    clients.server.configValueAtom(environmentId),
  ).pipe(
    Stream.map((config) => config?.environment.capabilities.serverBrowser === true),
    Stream.changes,
  );
  const tabs = (threadId: ThreadId) =>
    supported.pipe(
      Stream.switchMap((available) => {
        const flags = { type: "browserTabs", threadId, available };
        if (!available) return Stream.make({ ...flags, loaded: false, tabs: [], allowed: false });
        return AtomRegistry.toStream(
          registry,
          sessions(scopedThreadKey({ environmentId, threadId })),
        ).pipe(
          Stream.zipLatest(
            AtomRegistry.toStream(registry, preview.open.permissionAtom(environmentId)),
          ),
          Stream.map(([value, allowed]) => ({ ...flags, ...value, allowed })),
        );
      }),
    );

  const perform = Effect.fn("Armada.browser.request")(function* (
    request: Exclude<
      Request,
      { type: "attach" | "servers" | "view" | "painted" | "input" | "pause" }
    >,
  ) {
    switch (request.type) {
      case "openFile": {
        const { path, threadId, cwd } = request;
        if (environmentId !== primary || !previewDocument(path))
          return error("Open HTML and PDF documents on This computer.");
        const inside = mediaFileReference(path, cwd).relativePath !== undefined;
        const signed = yield* runEnvironmentRpcCommand(environmentId, WS_METHODS.assetsCreateUrl, {
          resource: { _tag: inside ? "workspace-file" : "media-file", threadId, path },
        });
        const url = resolveAssetUrl(yield* clients.httpBaseUrl, signed.relativeUrl);
        if (!url) return error("Could not prepare the document for preview.");
        const tab = yield* preview.open.run(registry, {
          environmentId,
          input: { threadId, runtime: "server", url },
        });
        return { kind: "opened", tab };
      }
      case "open": {
        const url = request.input.url ? yield* address(request.input.url) : undefined;
        const tab = yield* preview.open.run(registry, {
          environmentId,
          input: { ...request.input, runtime: "server", url },
        });
        return { kind: "opened", tab };
      }
      case "close":
        yield* preview.close.run(registry, { environmentId, input: request.input });
        return { kind: "closed", tabId: request.input.tabId };
      case "adjust":
        yield* preview.adjust.run(registry, { environmentId, input: request.input });
        return { kind: "updated" };
      case "upload": {
        const chooser = views.get(request.watchId)?.chooser;
        if (!chooser || chooser.id !== request.chooserId)
          return error("The page withdrew the file request.");
        const ok = yield* Files.upload(chooser.target, request.paths).pipe(
          Effect.orElseSucceed(() => false),
        );
        return ok
          ? { kind: "uploaded" }
          : error("Could not send these files. Each file must be at most 100 MB.");
      }
      case "download": {
        const file = views.get(request.watchId)?.downloads.get(request.downloadId);
        if (!file) return error("The download expired. Start the download again.");
        const result = yield* Files.download(file, request.destination).pipe(
          Effect.orElseSucceed(() => ({ kind: "failed" as const })),
        );
        return result.kind === "saved"
          ? { kind: "saved", downloadId: request.downloadId }
          : error(
              result.kind === "exists"
                ? "That file already exists. Choose another name."
                : "Could not save the download.",
            );
      }
    }
  });
  const handle = Effect.fn("Armada.browser.handle")(function* (id: number, request: Request) {
    const reply = (event: object) => ({ type: "browser", id, event });
    const failed = (cause: unknown) =>
      reply(error(thrownErrorMessage(cause) ?? "Browser request failed."));
    switch (request.type) {
      case "attach":
        return yield* watch(id, attach(id, request));
      case "servers":
        return yield* watch(
          id,
          AtomRegistry.toStreamResult(
            registry,
            preview.discoveredServers({ environmentId, input: {} }),
          ).pipe(
            Stream.map(({ servers }) => reply({ kind: "servers", servers })),
            Stream.catch((cause) => Stream.make(failed(cause))),
          ),
        );
      case "view":
        views.get(request.watchId)?.stream.setFrameCap(request.width, request.height);
        return;
      case "pause":
        views.get(request.watchId)?.stream.setPaused(request.paused);
        return;
      case "painted":
        views.get(request.watchId)?.painted(request.sequence);
        return;
      case "input": {
        const client = views.get(request.watchId)?.stream;
        if (request.input.type === "navigate") {
          const url = yield* Effect.result(address(request.input.url));
          if (url._tag === "Failure") return yield* watch(id, Stream.make(failed(url.failure)));
          if (!client?.send({ type: "navigate", url: url.success }))
            return yield* watch(
              id,
              Stream.make(reply(error("Take control of the tab to navigate."))),
            );
          return yield* watch(id, Stream.make(reply({ kind: "updated" })));
        } else client?.send(request.input);
        return;
      }
      default:
        return yield* watch(
          id,
          Stream.fromEffect(
            perform(request).pipe(Effect.match({ onSuccess: reply, onFailure: failed })),
          ),
        );
    }
  });
  return { tabs, handle };
}
