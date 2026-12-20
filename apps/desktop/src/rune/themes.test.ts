import { assert, it } from "@effect/vitest";
import { choices } from "./themes.ts";

// The native app rejects the whole event when one color is not an opaque hex it can parse.
it("sends every theme as opaque hex colors, leaving out appearances a theme lacks", () => {
  const themes = choices([
    {
      id: "nightfall",
      name: "Nightfall",
      appearance: "dark",
      canvas: "#1a1b26",
      accent: "#7aa2f7",
      css: ".sidebar { opacity: 0.9 }",
    },
    {
      id: "paper",
      name: "Paper",
      appearance: "light",
      colors: { canvas: "rgb(250 248 240)", border: "#00000020", text: "hsl(0 0% 10%)" },
    },
  ]);

  for (const theme of themes) {
    for (const colors of [theme.light, theme.dark]) {
      for (const color of Object.values(colors ?? {})) assert.match(color, /^#[0-9a-f]{6}$/);
    }
  }
  const nightfall = themes.find((theme) => theme.id === "nightfall");
  assert.isTrue(nightfall?.custom && nightfall.css);
  assert.isNull(nightfall?.light);
  assert.equal(nightfall?.dark?.bg, "#1a1b26");
  const paper = themes.find((theme) => theme.id === "paper");
  assert.equal(paper?.light?.bg, "#faf8f0");
  assert.equal(paper?.light?.line, "#dbd9d2");
  assert.isNull(paper?.dark);
  for (const theme of themes.filter((theme) => !theme.custom)) {
    assert.isTrue(theme.light !== null && theme.dark !== null, theme.id);
  }
});
