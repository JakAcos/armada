import { assert, it } from "@effect/vitest";
import { describeFile } from "./attachments.ts";

it("trusts the image header over the extension and keeps other files out of the image pipeline", () => {
  const png = Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10);
  const text = new TextEncoder().encode("plain text");
  assert.equal(describeFile("scan.jpg", png.length, png).mimeType, "image/png");
  assert.equal(describeFile("scan", png.length, png).type, "image");
  assert.equal(describeFile("notes.png", text.length, text).type, "file");
  assert.equal(describeFile("notes.png", text.length, text).mimeType, "application/octet-stream");
  assert.equal(describeFile("notes.PDF", 100, new Uint8Array()).mimeType, "application/pdf");
});
