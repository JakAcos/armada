import { resolveAssetUrl } from "@t3tools/client-runtime/state/assets";
import {
  createAttachmentEnvironmentAtoms,
  runAttachmentUploadCycle,
} from "@t3tools/client-runtime/state/attachments";
import {
  type AttachmentCreateUploadUrlInput,
  ChatAttachment,
  getProviderAttachmentLimitError,
  PROVIDER_SEND_TURN_MAX_ATTACHMENTS,
  PROVIDER_SEND_TURN_MAX_DIRECT_FILE_BYTES,
  PROVIDER_SEND_TURN_MAX_IMAGE_BYTES,
  PROVIDER_SEND_TURN_SUPPORTED_IMAGE_MIME_TYPES,
  SnapShotSource,
  TrimmedNonEmptyString,
} from "@t3tools/contracts";
import { serializeComposerFileLink } from "@t3tools/shared/composerTrigger";
import { hostPreviewMimeTypeFromExtension } from "@t3tools/shared/filePreview";
import { imageMimeTypeFromBytes } from "@t3tools/shared/image";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as FileSystem from "effect/FileSystem";
import * as Path from "effect/Path";
import * as Schema from "effect/Schema";
import { FetchHttpClient, HttpClient, HttpClientRequest, HttpClientResponse } from "effect/http";

import type { Clients } from "./clients.ts";

export const Drop = Schema.Struct({
  action: Schema.Literal("prepareDrop"),
  paths: Schema.Array(Schema.NonEmptyString.check(Schema.isMaxLength(65536))).check(
    Schema.isMaxLength(PROVIDER_SEND_TURN_MAX_ATTACHMENTS),
  ),
});

export const prepareDrop = Effect.fn("Armada.attachments.prepareDrop")(function* (
  paths: ReadonlyArray<string>,
  local: boolean,
) {
  const fs = yield* FileSystem.FileSystem;
  const path = yield* Path.Path;
  const entries = yield* Effect.forEach(
    new Set(paths),
    (file) =>
      path.isAbsolute(file) && !file.includes("\0")
        ? fs.stat(file).pipe(
            Effect.map((stat) => ({ file, kind: stat.type })),
            Effect.orElseSucceed(() => ({ file, kind: null })),
          )
        : Effect.succeed({ file, kind: null }),
    { concurrency: 4 },
  );
  const files: string[] = [];
  const links: string[] = [];
  let error: string | undefined;
  for (const { file, kind } of entries) {
    if (kind === "File") files.push(file);
    else if (kind === "Directory" && !local)
      error = "Folders can only be referenced in a conversation on this computer.";
    else if (kind === "Directory" && !/[\r\n]/.test(file))
      links.push(serializeComposerFileLink(file));
    else error ??= "Some dropped paths could not be read. Choose a regular file or folder.";
  }
  return { files, links, error };
});

export const Source = Schema.Struct({
  localId: Schema.optionalKey(TrimmedNonEmptyString),
  path: TrimmedNonEmptyString,
  name: TrimmedNonEmptyString.check(Schema.isMaxLength(255)),
  capture: Schema.optionalKey(
    Schema.Struct({
      appName: SnapShotSource.fields.appName,
      windowTitle: SnapShotSource.fields.windowTitle,
      capturedAt: Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 8640000000000000 })),
    }),
  ),
});

class AttachmentError extends Schema.TaggedError<AttachmentError>()("AttachmentError", {
  message: Schema.String,
}) {}

const decodeAttachment = Schema.decodeUnknownEffect(ChatAttachment);
const failure = (message: string) => new AttachmentError({ message });

export function describeFile(
  name: string,
  sizeBytes: number,
  header: Uint8Array,
): AttachmentCreateUploadUrlInput {
  const detected = imageMimeTypeFromBytes(header);
  const image = PROVIDER_SEND_TURN_SUPPORTED_IMAGE_MIME_TYPES.find((type) => type === detected);
  if (image) return { type: "image", mimeType: image, sizeBytes, name };
  const extension = name.slice(name.lastIndexOf(".")).toLowerCase();
  const reported = hostPreviewMimeTypeFromExtension(extension);
  const mimeType =
    reported && !reported.startsWith("image/") ? reported : "application/octet-stream";
  return { type: "file", mimeType, sizeBytes, name };
}

export const inspect = Effect.fn("Armada.attachments.inspect")(function* (
  source: typeof Source.Type,
) {
  const fs = yield* FileSystem.FileSystem;
  const path = yield* Path.Path;
  if (!path.isAbsolute(source.path)) return yield* failure("Choose a local file to attach.");
  const stat = yield* fs
    .stat(source.path)
    .pipe(
      Effect.mapError(() =>
        failure("Could not read " + source.name + ". Reattach the file or remove it."),
      ),
    );
  if (stat.type !== "File") return yield* failure(source.name + " is not a regular file.");
  const size = Number(stat.size);
  if (!size) return yield* failure(source.name + " is empty.");
  if (size > PROVIDER_SEND_TURN_MAX_DIRECT_FILE_BYTES)
    return yield* failure(source.name + " exceeds the file upload limit.");
  const handle = yield* fs.open(source.path);
  const header = new Uint8Array(12);
  const read = yield* handle.read(header);
  const upload = describeFile(source.name, size, header.subarray(0, read));
  if (upload.type === "image" && size > PROVIDER_SEND_TURN_MAX_IMAGE_BYTES) {
    return yield* failure(source.name + " exceeds the image upload limit.");
  }
  const capture = upload.type === "image" ? source.capture : undefined;
  return {
    path: source.path,
    upload,
    source: capture
      ? {
          kind: "snap-shot" as const,
          appName: capture.appName,
          windowTitle: capture.windowTitle,
          capturedAt: DateTime.formatIso(DateTime.makeUnsafe(capture.capturedAt)),
        }
      : undefined,
  };
}, Effect.scoped);

const transfer = Effect.fn("Armada.attachments.transfer")(function* (
  url: string,
  path: string,
  mimeType: string,
) {
  const request = yield* HttpClientRequest.bodyFile(HttpClientRequest.post(url), path, {
    contentType: mimeType,
  });
  const response = yield* HttpClient.execute(request).pipe(
    Effect.flatMap(HttpClientResponse.filterStatusOk),
    Effect.provideService(FetchHttpClient.StreamBodyFallback, "error"),
  );
  yield* response.arrayBuffer;
});

export const upload = Effect.fn("Armada.attachments.upload")(function* (
  { runtime, registry, environmentId, httpBaseUrl }: Clients,
  sources: ReadonlyArray<typeof Source.Type>,
) {
  const services = yield* Effect.context<FileSystem.FileSystem | HttpClient.HttpClient>();
  const files = yield* Effect.forEach(sources, inspect, { concurrency: 4 });
  const problem = getProviderAttachmentLimitError(
    files.map(({ upload }) => ({ ...upload, type: upload.type ?? "image" })),
  );
  if (problem) return yield* failure(problem);
  const { createUploadUrl, remove } = createAttachmentEnvironmentAtoms(runtime);
  const discard = (attachmentId: string) =>
    remove.run(registry, { environmentId, input: { attachmentId } }).pipe(Effect.ignore);
  const result: ChatAttachment[] = [];
  for (const { path, upload, source } of files) {
    const origin = yield* httpBaseUrl;
    const slot = yield* runAttachmentUploadCycle({
      registry,
      createUploadUrl,
      remove,
      environmentId,
      upload,
      resolveUploadUrl: (relative) => resolveAssetUrl(origin, relative),
      transport: (url) => transfer(url, path, upload.mimeType).pipe(Effect.provide(services)),
    });
    if (slot.status === "failed") {
      if (slot.attachmentId) yield* discard(slot.attachmentId);
      return yield* failure(
        "Could not upload " + upload.name + ". Check the file and connection and try again.",
      );
    }
    yield* Effect.addFinalizer((exit) =>
      Exit.isFailure(exit) ? discard(slot.attachmentId) : Effect.void,
    );
    result.push(
      yield* decodeAttachment({
        ...upload,
        ...(source ? { source } : {}),
        type: upload.type ?? "image",
        id: slot.attachmentId,
      }),
    );
  }
  return result;
});
