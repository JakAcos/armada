import type { EnvironmentId, EnvironmentTheme } from "@t3tools/contracts";
import { flattenThemeColor, themeColorWithAlpha } from "@t3tools/shared/mobileTheme";
import { themeColorToHex } from "@t3tools/shared/themeColors";
import { publishedThemeDefinitions } from "@t3tools/shared/themeFile";
import {
  BUILT_IN_THEMES,
  getThemeColorsForAppearance,
  MOBILE_DEFAULT_THEME_ID,
  T3_CODE_DARK_THEME_COLORS,
  T3_CODE_LIGHT_THEME_COLORS,
  type ThemeAppearance,
  type ThemeColors,
  type ThemeDefinition,
} from "@t3tools/shared/themePalettes";
import * as Stream from "effect/Stream";
import { Atom, AtomRegistry } from "effect/reactivity";
import type { Clients } from "./clients.ts";

/** The roles the native window paints, as opaque `#rrggbb`. */
function nativeColors(colors: ThemeColors, appearance: ThemeAppearance) {
  const canvas = flattenThemeColor(
    themeColorToHex(colors.canvas) ?? "#000000",
    appearance === "dark" ? "#000000" : "#ffffff",
  );
  const hex = (color: string) => flattenThemeColor(themeColorToHex(color) ?? canvas, canvas);
  const accent = hex(colors.messageAction);
  return {
    bg: canvas,
    side: hex(colors.sidebar),
    surface: hex(colors.surface),
    hover: hex(colors.accentSurface),
    line: hex(colors.border),
    ink: hex(colors.text),
    muted: hex(colors.textMuted),
    accent,
    accentInk: hex(colors.messageActionForeground),
    tint: flattenThemeColor(themeColorWithAlpha(accent, 0.16), canvas),
    warning: hex(colors.warningForeground),
    error: hex(colors.errorForeground),
  };
}

function choice(theme: ThemeDefinition, custom: boolean) {
  const colors = (appearance: ThemeAppearance) => {
    const palette = getThemeColorsForAppearance(theme, appearance);
    return palette && nativeColors(palette, appearance);
  };
  return {
    id: theme.id,
    label: theme.label,
    custom,
    css: theme.css !== undefined,
    light: colors("light"),
    dark: colors("dark"),
  };
}

const STOCK = [
  choice(
    {
      id: MOBILE_DEFAULT_THEME_ID,
      label: "T3 Code",
      appearance: "light",
      colors: T3_CODE_LIGHT_THEME_COLORS,
      variants: { dark: T3_CODE_DARK_THEME_COLORS },
    },
    false,
  ),
  ...BUILT_IN_THEMES.map((theme) => choice(theme, false)),
];

export function choices(published: ReadonlyArray<EnvironmentTheme>) {
  return [...STOCK, ...publishedThemeDefinitions(published).map((theme) => choice(theme, true))];
}

// Only the bundled server's published themes are offered, as the web client does with its local one.
export function make({ registry, server }: Clients, primary: EnvironmentId) {
  const config = server.configValueAtom(primary);
  const published = Atom.make((get): ReadonlyArray<EnvironmentTheme> | null => {
    const value = get(config);
    if (value === null) return null;
    if (value.environmentThemes !== undefined) return value.environmentThemes;
    return value.environment.capabilities.environmentThemes === true ? null : [];
  });
  return AtomRegistry.toStream(registry, published).pipe(
    Stream.changesWith((a, b) => a === b),
    Stream.map((themes) => ({
      type: "themes",
      complete: themes !== null,
      themes: choices(themes ?? []),
    })),
    Stream.changesWith((a, b) => JSON.stringify(a) === JSON.stringify(b)),
  );
}
