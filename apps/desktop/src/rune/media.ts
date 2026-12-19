import { resolveAssetUrl } from "@t3tools/client-runtime/state/assets";
import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import {
  ChatAttachmentId,
  PROVIDER_SEND_TURN_MAX_IMAGE_BYTES,
  TrimmedNonEmptyString,
  WS_METHODS,
} from "@t3tools/contracts";
import { decodeFilePreviewText, FILE_TEXT_PREVIEW_MAX_BYTES } from "@t3tools/shared/filePreview";
import { imageMimeTypeFromBytes } from "@t3tools/shared/image";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as Path from "effect/Path";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { HttpClient, HttpClientResponse } from "effect/http";
import type { Clients } from "./clients.ts";

const Attachment = Schema.Struct({
  action: Schema.Literal("attachment"),
  attachmentId: ChatAttachmentId,
  fileName: TrimmedNonEmptyString.check(Schema.isMaxLength(255)),
  mimeType: TrimmedNonEmptyString.check(Schema.isMaxLength(100)),
  sizeBytes: Schema.Int.check(Schema.isGreaterThanOrEqualTo(0)),
  destination: Schema.optionalKey(TrimmedNonEmptyString),
});

export const Command = Schema.Union([
  Attachment,
  Schema.Struct({
    action: Schema.Literal("exportPlan"),
    destination: TrimmedNonEmptyString,
    markdown: Schema.NonEmptyString,
  }),
]);

export function preview(bytes: Uint8Array) {
  if (imageMimeTypeFromBytes(bytes)) return { kind: "image" as const, data: bytes.toBase64() };
  if (bytes.length > FILE_TEXT_PREVIEW_MAX_BYTES) return { kind: "binary" as const };
  const decoded = Option.liftThrowable(decodeFilePreviewText)(bytes);
  return Option.isSome(decoded)
    ? { kind: "text" as const, text: decoded.value.text }
    : { kind: "binary" as const };
}

export const saveDownload = Effect.fn("Armada.media.saveDownload")(function* <E>(
  destination: string,
  sizeBytes: number,
  body: Stream.Stream<Uint8Array, E>,
) {
  const path = yield* Path.Path;
  if (!path.isAbsolute(destination)) return { kind: "failed" as const };
  const fs = yield* FileSystem.FileSystem;
  const temporary = yield* fs.makeTempFileScoped({
    directory: path.dirname(destination),
    prefix: ".armada-",
  });
  yield* fs.chmod(temporary, 0o600);
  let received = 0;
  yield* body.pipe(
    Stream.takeUntil((chunk) => {
      received += chunk.byteLength;
      return received > sizeBytes;
    }),
    Stream.run(fs.sink(temporary)),
  );
  const saved = yield* fs.stat(temporary);
  if (saved.size !== BigInt(sizeBytes)) return { kind: "failed" as const };
  // A same-directory link publishes only a complete file and cannot overwrite a racing save.
  return yield* fs.link(temporary, destination).pipe(
    Effect.as({ kind: "saved" as const }),
    Effect.catchIf(
      (error) => error.reason._tag === "AlreadyExists",
      () => Effect.succeed({ kind: "exists" as const }),
    ),
  );
}, Effect.scoped);

export const read = Effect.fn("Armada.media.read")(function* (
  { environmentId, httpBaseUrl }: Clients,
  { attachmentId, fileName, mimeType, sizeBytes, destination }: typeof Attachment.Type,
) {
  const signed = yield* runEnvironmentRpcCommand(environmentId, WS_METHODS.assetsCreateUrl, {
    resource: { _tag: "attachment", attachmentId, fileName, mimeType, disposition: "attachment" },
  });
  const url = resolveAssetUrl(yield* httpBaseUrl, signed.relativeUrl);
  if (!url) return { kind: "failed" as const };
  const response = yield* HttpClient.get(url).pipe(
    Effect.flatMap(HttpClientResponse.filterStatusOk),
  );
  if (destination !== undefined)
    return yield* saveDownload(destination, sizeBytes, response.stream);
  const limit = mimeType.startsWith("image/")
    ? PROVIDER_SEND_TURN_MAX_IMAGE_BYTES
    : FILE_TEXT_PREVIEW_MAX_BYTES;
  let length = 0;
  const buffer = yield* response.stream.pipe(
    Stream.takeUntil((chunk) => {
      length += chunk.length;
      return length > limit;
    }),
    Stream.mkArrayBuffer,
  );
  return length > limit ? { kind: "binary" as const } : preview(new Uint8Array(buffer));
});

export const handle = Effect.fn("Armada.media.handle")(function* (
  clients: Clients,
  id: number,
  request: typeof Command.Type,
) {
  if (request.action === "exportPlan") {
    const bytes = new TextEncoder().encode(request.markdown);
    const result = yield* saveDownload(
      request.destination,
      bytes.byteLength,
      Stream.make(bytes),
    ).pipe(Effect.orElseSucceed(() => ({ kind: "failed" as const })));
    return { type: "attachment", id, result };
  }
  const result = yield* read(clients, request).pipe(
    Effect.scoped,
    Effect.orElseSucceed(() => ({ kind: "failed" as const })),
  );
  return { type: "attachment", id, result };
});
