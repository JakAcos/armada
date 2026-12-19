import type { PullRequestActivity, PullRequestThreadComment } from "@t3tools/contracts";
import { expect, it } from "vite-plus/test";
import { activity } from "./forgeRows.ts";

it("shows inline and whole-request discussions once even when they also appear in the host timeline", () => {
  const reply = (id: string): PullRequestThreadComment => ({
    id,
    author: null,
    body: "Same feedback",
    createdAt: "2026-10-30T00:00:00.000Z",
    url: null,
  });
  const inline = {
    id: "a",
    path: "index.ts",
    line: 8,
    side: "right" as const,
    isResolved: false,
    isOutdated: false,
    comments: [reply("a1")],
  };
  const overview = { ...inline, id: "b", line: null, path: null, comments: [reply("b1")] };
  const input: PullRequestActivity = {
    commits: [],
    commentCount: 3,
    commentsTruncated: false,
    reviewThreadsTruncated: true,
    comments: ["a1", "b1", "c1"].map((id) => ({
      ...reply(id),
      kind: "issue-comment",
      path: null,
      reviewState: null,
    })),
    reviewThreads: [inline],
    overviewThreads: [overview],
  };
  const result = activity(input);
  expect(result.comments.map(({ id }) => id)).toEqual(["c1"]);
  expect(result.threads.map(({ id }) => id)).toEqual(["a", "b"]);
  expect(result.truncated).toBe(true);
});
