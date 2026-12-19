import * as NodeServices from "@effect/platform-node/NodeServices";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as Path from "effect/Path";
import * as Stream from "effect/Stream";
import { assert, it } from "@effect/vitest";
import { preview, saveDownload } from "./media.ts";
import { describeFile, inspect, prepareDrop } from "./attachments.ts";

it("trusts the image header over the extension and keeps other files out of the image pipeline", () => {
  const png = Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10);
  const text = new TextEncoder().encode("plain text");
  assert.equal(preview(png).kind, "image");
  assert.deepEqual(preview(text), { kind: "text", text: "plain text" });
  assert.deepEqual(preview(Uint8Array.of(0, 0, 0, 45)), { kind: "binary" });
  assert.equal(describeFile("scan.jpg", png.length, png).mimeType, "image/png");
  assert.equal(describeFile("scan", png.length, png).type, "image");
  assert.equal(describeFile("notes.png", text.length, text).type, "file");
  assert.equal(describeFile("notes.png", text.length, text).mimeType, "application/octet-stream");
  assert.equal(describeFile("notes.PDF", 100, new Uint8Array()).mimeType, "application/pdf");
});

it.effect("only opted-in images carry window details into the message", () =>
  Effect.gen(function* () {
    const fs = yield* FileSystem.FileSystem;
    const path = yield* fs.makeTempFileScoped();
    const file = { path, name: "Screenshot.png" };
    const capture = { appName: "Editor", windowTitle: "Report", capturedAt: 86400000 };
    yield* fs.writeFileString(path, "a replacement file");
    assert.isUndefined((yield* inspect({ ...file, capture })).source);
    yield* fs.writeFile(path, Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10));
    assert.isUndefined((yield* inspect(file)).source);
    const shot = yield* inspect({ ...file, capture });
    assert.deepEqual(shot.source, {
      ...capture,
      kind: "snap-shot",
      capturedAt: "1970-01-02T00:00:00.000Z",
    });
    assert.notProperty(shot.upload, "source");
  }).pipe(Effect.provide(NodeServices.layer)),
);

it.effect("dropped folders become local links and never remote attachments", () =>
  Effect.gen(function* () {
    const fs = yield* FileSystem.FileSystem;
    const path = yield* Path.Path;
    const dir = yield* fs.makeTempDirectoryScoped();
    const folder = path.join(dir, "Quick [sample]");
    yield* fs.makeDirectory(folder);
    const file = path.join(dir, "notes.md");
    yield* fs.writeFileString(file, "a readme");
    const paths = [folder, file, folder, file];
    const local = yield* prepareDrop(paths, true);
    assert.deepEqual(local.files, [file]);
    assert.lengthOf(local.links, 1);
    assert.include(local.links[0], "Quick%20%5Bsample%5D");
    const remote = yield* prepareDrop(paths, false);
    assert.deepEqual(remote.files, [file]);
    assert.deepEqual(remote.links, []);
    assert.isString(remote.error);
    assert.notInclude(JSON.stringify(remote), "Quick");
    const invalid = yield* prepareDrop([path.join(dir, "missing"), ".", file], true);
    assert.deepEqual(invalid.files, [file]);
    assert.deepEqual(invalid.links, []);
    assert.isString(invalid.error);
  }).pipe(Effect.provide(NodeServices.layer)),
);

it.effect("a download publishes only complete bytes and never replaces an existing file", () =>
  Effect.gen(function* () {
    const fs = yield* FileSystem.FileSystem;
    const path = yield* Path.Path;
    const dir = yield* fs.makeTempDirectoryScoped();
    const target = path.join(dir, "photo.png");
    const bytes = Stream.make(Uint8Array.of(1, 2), Uint8Array.of(3));
    for (const size of [2, 4]) {
      assert.equal((yield* saveDownload(target, size, bytes)).kind, "failed");
      assert.deepEqual(yield* fs.readDirectory(dir), []);
    }
    assert.equal((yield* saveDownload(target, 3, bytes)).kind, "saved");
    assert.equal((yield* saveDownload(target, 1, Stream.make(Uint8Array.of(7)))).kind, "exists");
    assert.deepEqual(Array.from(yield* fs.readFile(target)), [1, 2, 3]);
    if (path.sep === "/") assert.equal((yield* fs.stat(target)).mode & 0o077, 0);
    assert.deepEqual(yield* fs.readDirectory(dir), ["photo.png"]);
  }).pipe(Effect.provide(NodeServices.layer)),
);
