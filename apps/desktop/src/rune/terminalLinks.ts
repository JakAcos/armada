import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import {
  FILESYSTEM_METADATA_BATCH_LIMIT,
  FILESYSTEM_METADATA_PATH_MAX_LENGTH,
  WS_METHODS,
  type EnvironmentId,
  type FilesystemGetMetadataResult,
} from "@t3tools/contracts";
import { parseFileUrlHref, splitFilePathPosition } from "@t3tools/shared/fileLinks";
import { safeDecodeURIComponent } from "@t3tools/shared/markdownLinks";
import { isAbsolutePath, isNetworkPath, workspaceRelativeFilePath } from "@t3tools/shared/path";
import {
  isTerminalUrl,
  resolveTerminalLinkTarget,
  terminalLinkAtOffset,
  type TerminalLinkReading,
} from "@t3tools/terminal-ghostty/links";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";

const Text = Schema.NonEmptyString.check(Schema.isMaxLength(16384));
export const Input = Schema.Struct({
  cwd: Schema.NonEmptyString,
  hit: Schema.Union([
    Schema.Struct({ hyperlink: Text }),
    Schema.Struct({ line: Text, offset: Schema.Int.check(Schema.isGreaterThanOrEqualTo(0)) }),
  ]),
});

interface Host {
  readonly hostname?: string | undefined;
  readonly homeDirectory?: string | undefined;
}

function file(text: string, cwd: string, host: Host) {
  const resolved = resolveTerminalLinkTarget(text, cwd, host.hostname, host.homeDirectory);
  const uri = parseFileUrlHref(resolved);
  const position = uri ? splitFilePathPosition("", uri.hash) : splitFilePathPosition(resolved);
  const path = uri ? safeDecodeURIComponent(uri.path) : position.path;
  if (
    !isAbsolutePath(path) ||
    isNetworkPath(path) ||
    path.length > FILESYSTEM_METADATA_PATH_MAX_LENGTH ||
    path.includes("\0")
  )
    return null;
  const relative = workspaceRelativeFilePath(path, cwd);
  if (relative === null) return null;
  const { line, column } = position;
  return {
    path,
    relative,
    ...(Number.isSafeInteger(line) ? { line } : {}),
    ...(Number.isSafeInteger(column) ? { column } : {}),
  };
}

export function readings({ cwd, hit }: typeof Input.Type, host: Host) {
  const first: TerminalLinkReading | null =
    "hyperlink" in hit
      ? { text: hit.hyperlink, start: 0, end: 0 }
      : terminalLinkAtOffset(hit.line, hit.offset, cwd);
  if (!first) return null;
  if (isTerminalUrl(first.text)) {
    const url = URL.parse(first.text);
    if (!url || url.username || url.password) return null;
    return { url: url.href };
  }
  if (
    /^[a-z][a-z0-9+.-]+:/iu.test(first.text) &&
    !/^file:\/\//iu.test(first.text) &&
    "hyperlink" in hit
  )
    return null;
  const files = [];
  for (let next: TerminalLinkReading | undefined = first; next; next = next.fallback) {
    const candidate = file(next.text, cwd, host);
    if (!candidate) return null;
    files.push(candidate);
    if (files.length === FILESYSTEM_METADATA_BATCH_LIMIT) break;
  }
  return { files };
}

export function choose(
  files: ReadonlyArray<NonNullable<ReturnType<typeof file>>>,
  { entries }: FilesystemGetMetadataResult,
) {
  for (const [index, candidate] of files.entries()) {
    const kind = entries[index]?.kind;
    if (kind === "file" || kind === "directory")
      return { kind, path: candidate.relative, line: candidate.line, column: candidate.column };
  }
  return null;
}

export const resolve = Effect.fn("Armada.terminal.resolveLink")(function* (
  environmentId: EnvironmentId,
  id: number,
  input: typeof Input.Type,
  host: Host,
) {
  const base = { type: "terminalLink", id };
  const target = readings(input, host);
  if (!target) return { ...base, error: "Choose a web address or a file in this workspace." };
  if ("url" in target) return { ...base, url: target.url };
  const files = target.files;
  return yield* runEnvironmentRpcCommand(environmentId, WS_METHODS.filesystemGetMetadata, {
    paths: files.map((entry) => entry.path),
  }).pipe(
    Effect.match({
      onSuccess: (result) => {
        const file = choose(files, result);
        return file
          ? { ...base, file }
          : { ...base, error: "This path does not exist or cannot be read." };
      },
      onFailure: () => ({ ...base, error: "Could not check this file on the selected server." }),
    }),
  );
});
