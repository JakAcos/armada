import { thrownErrorMessage } from "@t3tools/client-runtime/errors";
import {
  type EnvironmentId,
  type ResolvedKeybindingsConfig,
  ServerUpsertKeybindingInput,
} from "@t3tools/contracts";
import {
  defaultBindingForBinding,
  mergeWithDefaultKeybindings,
  shortcutToKeybindingInput,
  whenAstToExpression,
} from "@t3tools/shared/keybindings";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";

export const Command = Schema.Struct({
  action: Schema.Literal("keybindings"),
  request: ServerUpsertKeybindingInput,
});

/** Every rule in order, later rules winning, as the app matches them; `when` stays parsed. */
function rules(keybindings: ResolvedKeybindingsConfig) {
  return keybindings.map((binding) => {
    const key = shortcutToKeybindingInput(binding.shortcut);
    const when = whenAstToExpression(binding.whenAst);
    const fallback = defaultBindingForBinding(binding, keybindings);
    const defaults = fallback && {
      key: shortcutToKeybindingInput(fallback.shortcut),
      when: whenAstToExpression(fallback.whenAst),
    };
    return {
      command: binding.command,
      key,
      when,
      whenAst: binding.whenAst ?? null,
      custom: defaults?.key !== key || defaults.when !== when,
      default: defaults ?? null,
    };
  });
}

// Global shortcuts follow the primary environment, as on the web, whichever machine is open.
export function make({ registry, server }: Clients, primary: EnvironmentId) {
  const config = server.configValueAtom(primary);
  const custom = Atom.make((get) => get(config)?.keybindings ?? null);
  const writable = server.upsertKeybinding.permissionAtom(primary);
  const view = Atom.make((get) => ({
    type: "keybindings",
    writable: get(custom) !== null && get(writable),
    rules: rules(mergeWithDefaultKeybindings(get(custom) ?? [])),
  }));
  const observe = AtomRegistry.toStream(registry, view).pipe(
    Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
  );

  const save = Effect.fn("Armada.keybindings.save")(function* (input: ServerUpsertKeybindingInput) {
    if (!registry.get(writable)) return { error: "This connection cannot change shortcuts." };
    const result = yield* server.upsertKeybinding.run(registry, { environmentId: primary, input });
    return { rules: rules(mergeWithDefaultKeybindings(result.keybindings)) };
  });

  const handle = (id: number, input: ServerUpsertKeybindingInput) =>
    Stream.fromEffect(
      save(input).pipe(
        Effect.catch((cause) =>
          Effect.succeed({ error: thrownErrorMessage(cause) ?? "Could not save the shortcut." }),
        ),
        Effect.map((result) => ({ type: "keybinding", id, ...result })),
      ),
    );
  return { observe, handle };
}
