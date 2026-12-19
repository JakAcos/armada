import { assert, it } from "@effect/vitest";
import { destinations, target, embedded } from "./fileLinks.ts";

it("opens source links on the machine that owns the workspace and keeps exact file names literal", () => {
  const file = (href: string, literal = false, cwd = "/repo") =>
    target({ href, cwd, literal }, "/home/test");
  assert.deepEqual(file("src/../a%20file.ts#L8C4"), {
    path: "/repo/a file.ts",
    relative: "a file.ts",
    line: 8,
    column: 4,
  });
  assert.deepEqual(file("nested/a#b?c:12", true), {
    path: "/repo/nested/a#b?c:12",
    relative: "nested/a#b?c:12",
  });
  assert.deepEqual(file("file:///D:/Project/lib.ts#L45", false, "d:\\project"), {
    path: "D:/Project/lib.ts",
    relative: "lib.ts",
    line: 45,
  });
  assert.deepEqual(file("~/docs/report.pdf"), {
    path: "/home/test/docs/report.pdf",
    relative: null,
  });
  for (const href of [
    "file://share/folder/foo.ts",
    "javascript:alert(1)",
    "data:text/plain,A",
    "https://example.org/x.ts",
    "file:///x%00.ts",
  ])
    assert.isNull(file(href), href);
});

it("offers image and code links, limiting automatic loading to images inside the current workspace", () => {
  const text = [
    "Read `src/start.ts:12`, skip `npm i` and [`docs/old.md`](new.md).",
    "![report](<assets/day 1.png>)",
    "![again](<assets/day 1.png>)",
    "![external](https://example.org/p.jpg)",
  ].join("\n");
  assert.deepEqual(destinations(text), {
    inlineFiles: [["src/start.ts:12", "src/start.ts:12"]],
    pictures: ["assets/day 1.png", "https://example.org/p.jpg"],
  });
  const load = (href: string) => embedded({ cwd: "/repo", href, literal: false });
  assert.equal(load("file:///repo/day%201.png"), "day 1.png");
  assert.equal(load("assets/day 1.png"), "assets/day 1.png");
  for (const href of [
    "/private.png",
    "../other.jpg",
    "/repo/../external.png",
    "/repo2/icon.png",
    "hello.ts",
    "https://example.org/p.jpg",
    "file://other/repo/a.jpg",
    "//host/img.png",
    "data:image/png;base64,AAA",
  ])
    assert.isNull(load(href), href);
});
