import { assert, it } from "@effect/vitest";
import type { VcsStatusResult } from "@t3tools/contracts";
import { initializeGT } from "gt-i18n";
import { statusSummary } from "./review.ts";

await initializeGT({ defaultLocale: "en" });

it("preserves the default branch warning and never offers mutations to a read-only session", () => {
  const status: VcsStatusResult = {
    isRepo: true,
    hasPrimaryRemote: true,
    isDefaultRef: true,
    refName: "main",
    hasWorkingTreeChanges: false,
    workingTree: { files: [], insertions: 0, deletions: 0 },
    hasUpstream: true,
    aheadCount: 1,
    behindCount: 0,
    pr: null,
  };
  assert.deepEqual(statusSummary(status, false).actions, []);
  assert.isTrue(
    statusSummary(status, true).actions.find((item) => item.action === "push")?.confirmDefault,
  );
  const withPr = {
    ...status,
    isDefaultRef: false,
    pr: {
      state: "open" as const,
      number: 42,
      title: "Ship it",
      url: "https://example.com/pull/42",
      baseRef: "main",
      headRef: "work",
    },
  };
  assert.deepEqual(
    statusSummary(withPr, false).actions.map((item) => item.action),
    ["open"],
  );
  const linked = statusSummary(
    {
      ...withPr,
      pr: { ...withPr.pr, url: "https://gitlab.com/team/development/app/-/merge_requests/42" },
    },
    false,
  );
  assert.include(linked.pr, { host: "gitlab.com", repository: "team/development/app", number: 42 });
  const selfHosted = statusSummary(
    { ...withPr, pr: { ...withPr.pr, url: "http://Forgejo.test:30731/harbor/lantern/pulls/42" } },
    false,
  );
  assert.include(selfHosted.pr, {
    host: "forgejo.test:30731",
    repository: "harbor/lantern",
    number: 42,
  });
  const unrelated = statusSummary(
    { ...withPr, pr: { ...withPr.pr, url: "https://github.com/example/project/pull/5" } },
    false,
  );
  assert.notProperty(unrelated.pr, "host");
  assert.isFalse(statusSummary(withPr, true).actions.some((item) => item.confirmDefault));
});
