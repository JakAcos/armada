import {
  type IssueDetail,
  type IssueListEntry,
  type IssueListResult,
  type PullRequestActivity,
  type PullRequestDetail,
  type PullRequestListEntry,
  type PullRequestListResult,
  pullRequestConversationThreads,
} from "@t3tools/contracts";

function base(item: IssueListEntry | PullRequestListEntry | PullRequestDetail) {
  return {
    title: item.title,
    project: item.projectTitle,
    author: item.author?.login,
    labels: item.labels.map((label) => label.name),
    url: item.url,
    updatedAt: item.updatedAt,
  };
}

function pull(item: PullRequestListEntry | PullRequestDetail) {
  return {
    ...base(item),
    displayKey: "#" + item.number,
    scope: item.repository,
    state: item.state === "open" && item.isDraft ? "Draft" : item.state,
    head: item.headBranch,
    base: item.baseBranch,
    additions: item.additions,
    deletions: item.deletions,
    conflict: item.mergeability === "conflicting",
    decision: item.reviewDecision,
    checks: "checksState" in item ? item.checksState : undefined,
    stack: "stack" in item ? item.stack : undefined,
  };
}

function issue(item: IssueListEntry) {
  return {
    ...base(item),
    scope: item.scope,
    displayKey: item.displayKey,
    state: item.state.name,
    assigned: item.assignees.map((actor) => actor.login),
    commentCount: item.commentCount,
  };
}

export function pulls(result: PullRequestListResult) {
  return {
    rows: result.entries.map((item) => ({
      ref: {
        projectId: item.projectId,
        host: item.host,
        repository: item.repository,
        number: item.number,
      },
      ...pull(item),
    })),
    errors: result.errors.map(({ projectTitle, message }) => projectTitle + " · " + message),
    cursors: result.nextCursors,
    truncated: result.truncated,
    unconfigured: result.providers
      .filter((host) => !host.configured)
      .map((host) => host.detail ?? host.host),
  };
}

export function issues(result: IssueListResult) {
  return {
    rows: result.entries.map((item) => ({
      ref: {
        projectId: item.projectId,
        host: item.host,
        tracker: item.tracker,
        scope: item.scope,
        key: item.key,
      },
      ...issue(item),
    })),
    errors: result.errors.map(({ projectTitle, message }) => projectTitle + " · " + message),
    cursors: result.nextCursors,
    unconfigured: result.trackers
      .filter((tracker) => !tracker.configured)
      .map((tracker) => tracker.detail ?? tracker.host),
  };
}

export function pullDetail(item: PullRequestDetail) {
  return {
    item: pull(item),
    body: item.body,
    viewer: item.viewer,
    headSha: item.headSha,
    changedFiles: item.changedFiles,
    reviewBy: item.reviewers.map((actor) => actor.login),
    checks: item.checks,
    supportsDiff: item.capabilities.diff,
    supportsStacks: item.capabilities.stacks === true,
    autoMerge: item.autoMergeEnabled,
    behind: item.behindBy,
  };
}

export function issueDetail(item: IssueDetail) {
  return {
    item: issue(item),
    body: item.body,
    viewer: item.viewer,
    comments: item.comments,
    commentsCursor: item.commentsCursor,
    commentsUnavailable: item.commentsUnavailable,
    linked: item.linkedPullRequests,
    events: item.events,
  };
}

export function activity(input: PullRequestActivity) {
  const threads = pullRequestConversationThreads(input);
  const threaded = new Set(
    threads.flatMap((thread) => thread.comments.map((comment) => comment.id)),
  );
  return {
    comments: input.comments.filter((comment) => !threaded.has(comment.id)),
    truncated: input.commentsTruncated || input.reviewThreadsTruncated === true,
    threads,
    commits: input.commits,
  };
}
