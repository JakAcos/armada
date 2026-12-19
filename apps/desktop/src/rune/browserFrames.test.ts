import { expect, it } from "vite-plus/test";
import { frameWindow } from "./browserFrames.ts";

it("drops obsolete browser frames under backpressure and ignores duplicate receipts", () => {
  const sent: number[][] = [];
  const frames = frameWindow((data, sequence) => sent.push([sequence, data.byteLength]));
  for (const size of [14, 15, 16, 17]) frames.push(new ArrayBuffer(size));
  expect(sent).toEqual([[1, 14]]);
  frames.painted(1);
  frames.push(new ArrayBuffer(18));
  frames.painted(1);
  expect(sent).toEqual([
    [1, 14],
    [2, 17],
  ]);
  frames.painted(2);
  frames.painted(3);
  frames.push(new ArrayBuffer(19));
  expect(sent).toEqual([
    [1, 14],
    [2, 17],
    [3, 18],
    [4, 19],
  ]);
});
