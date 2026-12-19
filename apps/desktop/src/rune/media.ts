import { resolveAssetUrl } from "@t3tools/client-runtime/state/assets";
import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import {
  type AssetResource,
  ChatAttachmentId,
  ThreadId,
  TurnItemId,
  NonNegativeInt,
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
import * as FileLinks from "./fileLinks.ts";

const Attachment = Schema.Struct({
  action: Schema.Literal("attachment"),
  attachmentId: ChatAttachmentId,
  fileName: TrimmedNonEmptyString.check(Schema.isMaxLength(255)),
  mimeType: TrimmedNonEmptyString.check(Schema.isMaxLength(100)),
  sizeBytes: Schema.Int.check(Schema.isGreaterThanOrEqualTo(0)),
  destination: Schema.optionalKey(TrimmedNonEmptyString),
});

const FilePreview = Schema.Struct({
  action: Schema.Literal("filePreview"),
  input: FileLinks.Location,
  threadId: Schema.NullOr(ThreadId),
  sizeBytes: Schema.Int.check(Schema.isGreaterThanOrEqualTo(0)),
  mimeType: TrimmedNonEmptyString,
  destination: Schema.optionalKey(TrimmedNonEmptyString),
});
const ToolImage = Schema.Struct({
  action: Schema.Literal("toolImage"),
  threadId: ThreadId,
  itemId: TurnItemId,
  index: NonNegativeInt,
  sizeBytes: Schema.optionalKey(NonNegativeInt),
  destination: Schema.optionalKey(TrimmedNonEmptyString),
});
const InlineImage = Schema.Struct({
  action: Schema.Literal("inlineImage"),
  input: FileLinks.Location,
  threadId: ThreadId,
});
export const Command = Schema.Union([
  Attachment,
  FilePreview,
  InlineImage,
  ToolImage,
  Schema.Struct({
    action: Schema.Literal("exportPlan"),
    destination: TrimmedNonEmptyString,
    markdown: Schema.NonEmptyString,
  }),
]);

export function preview(bytes: Uint8Array) {
  const mimeType = imageMimeTypeFromBytes(bytes);
  if (mimeType) return { kind: "image" as const, mimeType, data: bytes.toBase64() };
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
  { environmentId, httpBaseUrl, server, registry }: Clients,
  request:
    | typeof Attachment.Type
    | typeof FilePreview.Type
    | typeof InlineImage.Type
    | typeof ToolImage.Type,
) {
  let resource: AssetResource;
  if (request.action === "toolImage") {
    const { threadId, itemId, index } = request;
    resource = { _tag: "tool-output-image", threadId, itemId, index };
  } else if (request.action === "attachment") {
    const { attachmentId, fileName, mimeType } = request;
    resource = { _tag: "attachment", attachmentId, fileName, mimeType, disposition: "attachment" };
  } else {
    const { threadId, input } = request;
    const home = registry.get(server.configValueAtom(environmentId))?.homeDirectory;
    if (request.action === "inlineImage") {
      const path = FileLinks.embedded(input, home);
      if (!path) return { kind: "failed" as const };
      resource = { _tag: "workspace-file", threadId: request.threadId, path };
    } else {
      const file = FileLinks.target(input, home);
      if (!file) return { kind: "failed" as const };
      if (threadId) {
        resource = file.relative
          ? { _tag: "workspace-file", threadId, path: file.relative }
          : { _tag: "media-file", threadId, path: file.path, disposition: "attachment" };
      } else {
        if (!input.cwd || !file.relative) return { kind: "failed" as const };
        resource = {
          _tag: "draft-workspace-file",
          cwd: input.cwd,
          path: file.relative,
          disposition: "attachment",
        };
      }
    }
  }
  const signed = yield* runEnvironmentRpcCommand(environmentId, WS_METHODS.assetsCreateUrl, {
    resource,
  });
  if (
    (request.action === "inlineImage" || request.action === "toolImage") &&
    signed.imageDimensions &&
    signed.imageDimensions.width * signed.imageDimensions.height > 36_000_000
  )
    return { kind: "binary" as const };
  const url = resolveAssetUrl(yield* httpBaseUrl, signed.relativeUrl);
  if (!url) return { kind: "failed" as const };
  const response = yield* HttpClient.get(url).pipe(
    Effect.flatMap(HttpClientResponse.filterStatusOk),
  );
  if (request.action !== "inlineImage" && request.destination !== undefined) {
    if (request.sizeBytes === undefined) return { kind: "failed" as const };
    return yield* saveDownload(request.destination, request.sizeBytes, response.stream);
  }
  const limit =
    request.action === "inlineImage" ||
    request.action === "toolImage" ||
    request.mimeType.startsWith("image/")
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
  if (length > limit) return { kind: "binary" as const };
  const bytes = new Uint8Array(buffer);
  if (
    (request.action === "inlineImage" || request.action === "toolImage") &&
    !imageMimeTypeFromBytes(bytes)
  )
    return { kind: "binary" as const };
  return preview(bytes);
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
