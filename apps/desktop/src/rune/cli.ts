import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import { DesktopCliCommand } from "../app/DesktopCliCommand.ts";

const Action = Schema.Literals(["state", "install", "uninstall", "addToPath"]);
export const Command = Schema.Struct({ action: Schema.Literal("cli"), request: Action });

export const handle = Effect.fn("Armada.cli.handle")(function* (
  id: number,
  request: typeof Action.Type,
  local: boolean,
) {
  if (!local)
    return { type: "cli", id, error: "Manage the t3 command in the main window on This computer." };
  const cli = yield* DesktopCliCommand;
  if (request === "state") return { type: "cli", id, state: yield* cli.state };
  return yield* cli[request].pipe(
    Effect.match({
      onSuccess: (state) => ({ type: "cli", id, state }),
      onFailure: (error) => ({ type: "cli", id, error: error.message }),
    }),
  );
});
