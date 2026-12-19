import { filePreviewKind } from "@t3tools/shared/filePreview";
import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import {
  ProjectListEntriesInput,
  ProjectReadFileInput,
  type ProjectReadFileResult,
  type ProjectSearchEntriesResult,
  ProjectSearchContentsInput,
  ProjectSearchEntriesInput,
  ProjectWriteFileInput,
  WS_METHODS,
} from "@t3tools/contracts";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import type { Clients } from "./clients.ts";

const Request = Schema.Union([
  Schema.Struct({ type: Schema.Literal("list"), input: ProjectListEntriesInput }),
  Schema.Struct({ type: Schema.Literal("search"), input: ProjectSearchEntriesInput }),
  Schema.Struct({ type: Schema.Literal("grep"), input: ProjectSearchContentsInput }),
  Schema.Struct({ type: Schema.Literal("read"), input: ProjectReadFileInput }),
  Schema.Struct({
    type: Schema.Literal("write"),
    input: ProjectWriteFileInput,
    original: Schema.NullOr(Schema.String),
  }),
]);

export const Command = Schema.Struct({ action: Schema.Literal("files"), request: Request });

class SaveConflict extends Schema.TaggedError<SaveConflict>()("SaveConflict", {
  message: Schema.String,
}) {}

export function saveConflict(current: ProjectReadFileResult, original: string | null) {
  if (current.truncated || current.readOnly || current.contents.includes("\0")) {
    return "This file is read-only.";
  }
  if (original === null) {
    return current.exists === false ? null : "That file already exists. Choose another name.";
  }
  if (current.exists === false) return "The file was removed. Save a copy to keep these edits.";
  return original === current.contents
    ? null
    : "The file changed on disk. Save a copy or reload it.";
}

function markPreviews(result: ProjectSearchEntriesResult) {
  return {
    ...result,
    entries: result.entries.map((entry) => {
      if (entry.kind === "directory") return entry;
      const kind = filePreviewKind({ name: entry.path }, { richDocuments: false });
      return kind === "text" || kind === "markdown" || kind === "html"
        ? entry
        : { ...entry, preview: true };
    }),
  };
}

const run = Effect.fn("Armada.files.run")(function* (
  { environmentId, registry, writeFile }: Clients,
  request: typeof Request.Type,
) {
  switch (request.type) {
    case "list":
      return yield* runEnvironmentRpcCommand(
        environmentId,
        WS_METHODS.projectsListEntries,
        request.input,
      ).pipe(Effect.map(markPreviews));
    case "search":
      return yield* runEnvironmentRpcCommand(
        environmentId,
        WS_METHODS.projectsSearchEntries,
        request.input,
      ).pipe(Effect.map(markPreviews));
    case "grep":
      return yield* runEnvironmentRpcCommand(
        environmentId,
        WS_METHODS.projectsSearchContents,
        request.input,
      );
    case "read":
      return yield* runEnvironmentRpcCommand(
        environmentId,
        WS_METHODS.projectsReadFile,
        request.input,
      );
    case "write": {
      const { cwd, relativePath } = request.input;
      const current = yield* runEnvironmentRpcCommand(environmentId, WS_METHODS.projectsReadFile, {
        cwd,
        relativePath,
        allowMissing: true,
      });
      const conflict = saveConflict(current, request.original);
      if (conflict !== null) return yield* new SaveConflict({ message: conflict });
      return yield* writeFile.run(registry, {
        environmentId,
        input: request.original === null ? { ...request.input, createOnly: true } : request.input,
      });
    }
  }
});

export const handle = Effect.fn("Armada.files.handle")(function* (
  clients: Clients,
  id: number,
  request: typeof Request.Type,
) {
  if (request.type === "search" || request.type === "grep") yield* Effect.sleep("120 millis");
  return yield* run(clients, request).pipe(
    Effect.match({
      onSuccess: (data) => ({ type: "files", id, result: { kind: request.type, data } }),
      onFailure: (cause) => ({
        type: "files",
        id,
        error: thrownErrorMessage(cause) ?? "The file operation failed.",
      }),
    }),
  );
});
