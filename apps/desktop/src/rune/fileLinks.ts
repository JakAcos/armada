import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import { FILESYSTEM_METADATA_PATH_MAX_LENGTH, WS_METHODS } from "@t3tools/contracts";
import { resolveMarkdownLinkPath, type FilePathPosition } from "@t3tools/shared/fileLinks";
import { filePreviewKind, isWorkspaceImagePreviewPath } from "@t3tools/shared/filePreview";
import { mediaMimeType } from "@t3tools/shared/mediaPreview";
import {
  extractInlineCodeSpans,
  extractMarkdownLinkHrefs,
  inlineCodeFilePathCandidate,
  resolveMarkdownFileLink,
} from "@t3tools/shared/markdownLinks";
import {
  fileBasename,
  isAbsolutePath,
  isNetworkPath,
  workspaceRelativeFilePath,
} from "@t3tools/shared/path";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import type { Clients } from "./clients.ts";

const Href = Schema.NonEmptyString.check(Schema.isMaxLength(16_384));
export const Location = Schema.Struct({
  cwd: Schema.NullOr(Schema.NonEmptyString),
  href: Href,
  literal: Schema.Boolean,
});
export const Command = Schema.Struct({ action: Schema.Literal("openPath"), input: Location });

export function destinations(text: string) {
  const pictures = new Set<string>();
  if (text.includes("![")) {
    for (const href of extractMarkdownLinkHrefs(text, { imagesOnly: true })) {
      if (href.length <= 16384 && !/^data:/iu.test(href)) pictures.add(href);
      if (pictures.size >= 32) break;
    }
  }
  const inlineFiles = new Map<string, string>();
  for (const span of extractInlineCodeSpans(text)) {
    if (span.length > FILESYSTEM_METADATA_PATH_MAX_LENGTH) continue;
    const file = inlineCodeFilePathCandidate(span);
    if (file) inlineFiles.set(span, file);
    if (inlineFiles.size >= 128) break;
  }
  return {
    ...(pictures.size > 0 ? { pictures: [...pictures] } : {}),
    ...(inlineFiles.size > 0 ? { inlineFiles: [...inlineFiles] } : {}),
  };
}

export function target({ href, cwd, literal }: typeof Location.Type, home?: string) {
  const position: FilePathPosition | undefined = literal
    ? { path: cwd ? resolveMarkdownLinkPath(href, cwd) : href }
    : resolveMarkdownFileLink(href, cwd ?? undefined, cwd ?? undefined, home)?.position;
  if (!position) return null;
  const { path, line, column } = position;
  if (
    !isAbsolutePath(path) ||
    isNetworkPath(path) ||
    path.includes("\0") ||
    path.length > FILESYSTEM_METADATA_PATH_MAX_LENGTH
  )
    return null;
  return {
    path,
    relative: workspaceRelativeFilePath(path, cwd),
    ...(Number.isSafeInteger(line) ? { line } : {}),
    ...(Number.isSafeInteger(column) ? { column } : {}),
  };
}

export function embedded(input: typeof Location.Type, home?: string) {
  const file = target(input, home);
  if (!file?.relative || !isWorkspaceImagePreviewPath(file.path)) return null;
  return file.relative;
}

export const follow = Effect.fn("Armada.fileLinks.follow")(function* (
  { environmentId, server, registry }: Clients,
  id: number,
  input: typeof Location.Type,
) {
  const event = { type: "fileLink", id };
  const file = target(input, registry.get(server.configValueAtom(environmentId))?.homeDirectory);
  if (!file) return { ...event, error: "Choose a web address or a file on this environment." };
  const result = yield* runEnvironmentRpcCommand(environmentId, WS_METHODS.filesystemGetMetadata, {
    paths: [file.path],
  }).pipe(Effect.option);
  if (result._tag === "None")
    return { ...event, error: "This environment could not check the linked file." };
  const entry = result.value.entries[0];
  if (!entry || entry.kind === "other")
    return { ...event, error: "The linked file is missing or inaccessible." };
  if (entry.kind === "directory")
    return file.relative
      ? { ...event, file: { ...file, kind: "directory" } }
      : { ...event, error: "This directory is outside the workspace." };
  const name = fileBasename(file.path);
  const mimeType = entry.mimeType ?? mediaMimeType(file.path) ?? "application/octet-stream";
  const kind = filePreviewKind({ name, mimeType }, { richDocuments: false });
  return { ...event, file: { ...file, kind, name, mimeType, sizeBytes: entry.byteLength } };
});
