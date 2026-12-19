import { assert, it } from "@effect/vitest";
import { choose, readings } from "./terminalLinks.ts";

it("uses host metadata to resolve ambiguous output only within the clicked range", () => {
  const line = "./a.md:112:test";
  const input = (offset: number) => readings({ cwd: "/repo", hit: { line, offset } }, {});
  const files = input(5)?.files;
  assert.isDefined(files);
  assert.deepEqual(
    files.map((file) => file.path),
    ["/repo/a.md:112:test", "/repo/a.md"],
  );
  assert.equal(
    choose(files, { entries: [{ kind: "file" }, { kind: "file" }] })?.path,
    "a.md:112:test",
  );
  assert.deepEqual(choose(files, { entries: [null, { kind: "file" }] }), {
    kind: "file",
    path: "a.md",
    line: 112,
    column: undefined,
  });
  assert.isNull(choose(input(13)?.files ?? [], { entries: [null, { kind: "file" }] }));
});

it("reads an OSC file URI on the selected host without treating a numeric filename as a line", () => {
  const explicit = (hyperlink: string) =>
    readings(
      { cwd: "/repo", hit: { hyperlink } },
      { hostname: "builder", homeDirectory: "/home/runner" },
    );
  assert.deepEqual(explicit("file://builder/repo/a%20file:42#L3C5")?.files, [
    { path: "/repo/a file:42", relative: "a file:42", line: 3, column: 5 },
  ]);
  for (const hyperlink of [
    "file://unknown/repo/a",
    "file:///repo/%2e%2e/private",
    "../private",
    "~/private",
    "https://name:secret@example.org",
    "javascript:alert(1)",
    "file:///repo/%00",
    "\\\\other\\share\\code",
    "data:text/plain,hello",
  ])
    assert.isNull(explicit(hyperlink), hyperlink);
  assert.deepEqual(explicit("https://example.org/notes"), { url: "https://example.org/notes" });
  assert.deepEqual(
    readings(
      {
        cwd: "C:\\Repo",
        hit: { hyperlink: "file:///c:/repo/src/a%20file.ts#L9" },
      },
      {},
    )?.files,
    [{ path: "c:/repo/src/a file.ts", relative: "src/a file.ts", line: 9 }],
  );
});
