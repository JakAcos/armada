import { runEnvironmentRpcCommand } from "@t3tools/client-runtime/state/runtime";
import { type EnvironmentId, T3_PROJECT_FILE_NAME, WS_METHODS } from "@t3tools/contracts";
import { parseT3ProjectFile } from "@t3tools/shared/t3ProjectFile";
import * as Effect from "effect/Effect";

/** The project's t3.json: null when it has none, undefined when it could not be read. */
export const readT3ProjectFile = (environmentId: EnvironmentId, workspaceRoot: string) =>
  runEnvironmentRpcCommand(environmentId, WS_METHODS.projectsReadFile, {
    cwd: workspaceRoot,
    relativePath: T3_PROJECT_FILE_NAME,
    allowMissing: true,
  }).pipe(
    Effect.map((read) =>
      read.exists === false || read.truncated ? null : parseT3ProjectFile(read.contents),
    ),
    Effect.orElseSucceed(() => undefined),
  );
