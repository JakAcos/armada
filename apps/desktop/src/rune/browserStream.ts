import {
  createPreviewStreamClient,
  PREVIEW_STREAM_BASE_PATH,
  type PreviewStreamClient,
  type PreviewStreamDownload,
  type PreviewStreamFileChooser,
} from "@t3tools/client-runtime/preview/server-browser-stream";
import { resolveDeviceHubAccess } from "@t3tools/client-runtime/state/deviceHubAccess";
import * as Effect from "effect/Effect";
import * as Queue from "effect/Queue";
import * as Stream from "effect/Stream";
import type { Clients } from "./clients.ts";
import { frameWindow } from "./browserFrames.ts";
import type { Request } from "./browserInput.ts";

interface View {
  readonly stream: PreviewStreamClient;
  readonly painted: (sequence: number) => void;
  readonly downloads: Map<number, PreviewStreamDownload>;
  chooser: { id: number; target: PreviewStreamFileChooser } | null;
}
type Attach = Extract<Request, { type: "attach" }>;

export function createViews({ prepared }: Clients) {
  const views = new Map<number, View>();
  const attach = (id: number, request: Attach) =>
    Stream.unwrap(
      Effect.gen(function* () {
        const access = yield* resolveDeviceHubAccess({
          prepared: yield* prepared,
          hubBasePath: PREVIEW_STREAM_BASE_PATH,
        });
        const target = {
          access,
          threadId: request.threadId,
          tabId: request.tabId,
          maxWidth: request.width,
          maxHeight: request.height,
        };
        return Stream.callback<object>((output) =>
          Effect.acquireRelease(
            Effect.sync(() => {
              const push = (event: object) =>
                Queue.offerUnsafe(output, { type: "browser", id, event });
              const end = (event: object) => {
                push(event);
                Queue.endUnsafe(output);
              };
              const frames = frameWindow((frame, sequence) => {
                if (frame.byteLength > 8 * 1024 * 1024) {
                  end({ kind: "error", message: "The browser sent an oversized frame." });
                  return;
                }
                Queue.offerUnsafe(output, {
                  type: "browserFrame",
                  id,
                  sequence,
                  data: new Uint8Array(frame).toBase64(),
                });
              });
              let nextFile = 0;
              const downloads = new Map<number, PreviewStreamDownload>();
              const stream = createPreviewStreamClient(target, {
                onFrame: frames.push,
                onViewport: (viewport) => push({ kind: "viewport", ...viewport }),
                onConnectedChange: (connected) => push({ kind: "connected", connected }),
                onUnauthorized: () => end({ kind: "unauthorized" }),
                onUnavailable: (message) =>
                  end({ kind: "error", message: message || "The host browser is unavailable." }),
                onHostSetup: (setup) => end({ kind: "setup", ...setup }),
                onGone: () => end({ kind: "gone" }),
                onControl: (control) => push({ kind: "control", ...control }),
                onPopup: (tabId) => push({ kind: "popup", tabId }),
                onSelectMenu: (menu) => push({ kind: "select", menu }),
                onInspection: (inspection) => push({ kind: "inspection", ...inspection }),
                onPointer: (pointer) => push({ kind: "pointer", ...pointer }),
                onClipboard: (text) => push({ kind: "clipboard", text }),
                onFileChooser: (target) => {
                  view.chooser = target ? { id: ++nextFile, target } : null;
                  push({
                    kind: "chooser",
                    chooser: target
                      ? { id: nextFile, multiple: target.multiple, accept: target.accept }
                      : null,
                  });
                },
                onDownload: (file) => {
                  const downloadId = ++nextFile;
                  downloads.set(downloadId, file);
                  if (downloads.size > 10) {
                    const first = downloads.keys().next();
                    if (!first.done) downloads.delete(first.value);
                  }
                  push({
                    kind: "download",
                    downloadId,
                    fileName: file.fileName,
                    sizeBytes: file.sizeBytes,
                  });
                },
              });
              const view: View = { stream, painted: frames.painted, downloads, chooser: null };
              views.set(id, view);
              return view;
            }),
            (view) =>
              Effect.sync(() => {
                views.delete(id);
                view.stream.stop();
              }),
          ),
        );
      }),
    ).pipe(
      Stream.catch(() =>
        Stream.make({
          type: "browser",
          id,
          event: { kind: "error", message: "Could not authorize the browser stream." },
        }),
      ),
    );
  return { attach, views };
}
