// oxlint-disable-next-line effecttsgo/node-builtin-import -- Stream user-selected files into multipart bodies without buffering them in memory.
import * as NodeFS from "node:fs";
import type {
  PreviewStreamDownload,
  PreviewStreamFileChooser,
} from "@t3tools/client-runtime/preview/server-browser-stream";
import * as Effect from "effect/Effect";
import * as Path from "effect/Path";
import * as Schema from "effect/Schema";
import { HttpClient, HttpClientRequest, HttpClientResponse } from "effect/http";
import { saveDownload } from "./media.ts";

class SelectionError extends Schema.TaggedError<SelectionError>()("SelectionError", {}) {}
export const upload = Effect.fn("Armada.browser.upload")(function* (
  chooser: PreviewStreamFileChooser,
  paths: readonly string[],
) {
  if (!chooser.multiple && paths.length > 1) return false;
  const path = yield* Path.Path;
  const body = new FormData();
  for (const name of paths) {
    if (!path.isAbsolute(name)) return false;
    const blob = yield* Effect.tryPromise({
      try: () => NodeFS.openAsBlob(name),
      catch: () => new SelectionError({}),
    });
    if (blob.size > 100 * 1024 * 1024) return false;
    body.append("file", blob, path.basename(name));
  }
  yield* HttpClientRequest.post(chooser.uploadUrl).pipe(
    HttpClientRequest.bodyFormData(body),
    HttpClient.execute,
    Effect.flatMap(HttpClientResponse.filterStatusOk),
    Effect.flatMap((response) => response.text),
  );
  return true;
});

export const download = Effect.fn("Armada.browser.download")(function* (
  file: PreviewStreamDownload,
  destination: string,
) {
  const response = yield* HttpClient.get(file.url).pipe(
    Effect.flatMap(HttpClientResponse.filterStatusOk),
  );
  return yield* saveDownload(destination, file.sizeBytes, response.stream);
});
