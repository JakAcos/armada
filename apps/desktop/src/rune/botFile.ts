import { EnvironmentId, ProjectId, ThreadId, TrimmedNonEmptyString } from "@t3tools/contracts";
import * as Schema from "effect/Schema";

/**
 * A bot is only what a stock T3 Code server already has: a project folder with these files, one
 * pinned chat in it, and ordinary threads in other projects. Nothing on the server knows bots, so
 * the same chat keeps working from the T3 Code apps.
 */
export const BOT_FILE = ".armada/bot.json";

export const Bot = Schema.Struct({
  version: Schema.Literal(1),
  id: TrimmedNonEmptyString.check(Schema.isMaxLength(60), Schema.isPattern(/^[a-zA-Z0-9_-]+$/)),
  name: TrimmedNonEmptyString.check(Schema.isMaxLength(80)),
  threadId: ThreadId,
  /** What the user wrote for this bot; the rest of its AGENTS.md is generated. */
  instructions: Schema.String,
  projects: Schema.Array(
    Schema.Struct({
      title: TrimmedNonEmptyString,
      /** `repositoryIdentity.canonicalKey`, which is the same on every machine. */
      repository: Schema.NullOr(TrimmedNonEmptyString),
      places: Schema.Array(Schema.Struct({ environmentId: EnvironmentId, projectId: ProjectId })),
    }),
  ),
  /** Where work may run, in the order the user prefers. */
  machines: Schema.Array(Schema.Struct({ environmentId: EnvironmentId, name: Schema.String })),
});
export type Bot = typeof Bot.Type;

export const decodeBot = Schema.decodeUnknownOption(Schema.fromJsonString(Bot));

/** Threads the bot starts join the group of its chat, on this machine and on linked ones. */
export const botGroupId = (bot: Pick<Bot, "id">) => `bot-${bot.id}`;

const oneLine = (text: string) => text.replace(/\s+/g, " ").replaceAll("`", "'").trim();

function places(bot: Bot, project: Bot["projects"][number]) {
  const lines = bot.machines.map((machine) => {
    const place = project.places.find((entry) => entry.environmentId === machine.environmentId);
    const where = place ? `projectId \`${place.projectId}\`` : "not known to be here";
    return `- ${oneLine(machine.name)}: ${where}`;
  });
  const repository = project.repository ? ` (\`${oneLine(project.repository)}\`)` : "";
  return [`### ${oneLine(project.title)}${repository}`, "", ...lines].join("\n");
}

function instructions(bot: Bot, home: EnvironmentId) {
  const machines = bot.machines.map(
    (machine, index) =>
      `${index + 1}. ${oneLine(machine.name)}: environmentId \`${machine.environmentId}\`` +
      (machine.environmentId === home ? " (this chat runs here)" : ""),
  );
  const own = bot.instructions.trim();
  return `<!-- Armada writes this file from ${BOT_FILE}. Change it in the bot's settings. -->

# ${oneLine(bot.name)}

You are ${oneLine(bot.name)}, the bot for the projects below. The user talks to you in this one
ongoing chat. You run the work in separate T3 Code threads, which the user can open to look closer.
The user set you up to work this way, so starting those threads is what they asked for. This folder
holds only your own files. It is not one of the projects.

## Work threads

- Answer from this chat only when you need no files or commands from a project. Everything else,
  a question about the code included, goes to a work thread.
- Before you start one, check whether the message is about work you already started. If it is, send
  it to that thread with \`t3_thread_send\`.
- Start work with \`t3_thread_launch\`. Give it the \`environmentId\` and \`projectId\` of the machine
  you picked, a short \`title\`, and \`notifyOnCompletion: true\`. The thread cannot see this chat, so
  put all that it needs in \`message\`.
- Work threads use this chat's model and permissions. On the machine this chat runs on that happens
  by itself, so leave out \`modelSelection\` and \`runtimeMode\`. For another machine, pass both, with
  the \`inheritedProviderInstanceId\`, \`inheritedModel\`, \`inheritedOptions\` and \`runtimeMode\` that
  \`orchestrator_capabilities\` gives you when you leave out its \`environmentId\`, unless the user
  asks for others. If that machine refuses them, tell the user. Do not pick another model yourself.
- Work that changes files gets \`workspaceStrategy\` \`worktree\`. Work that only reads uses the default.
- Use one thread for each independent job. Do not use subagents or \`delegate_task\` for project work.
  The user cannot find those next to your other threads.
- After a launch, say in a line or two what you started and on which machine, with its \`link\`. Then
  end your turn. Do not wait or poll.
- You are woken when the first turn of a thread you launched ends. Read it with \`t3_thread_read\`
  and tell the user the result. This is automatic, so never ask for a report in the launch
  \`message\`: you would be woken twice and tell the user the same thing twice.
- A message you send to a thread later does not wake you. If the thread is on the machine this chat
  runs on, end that later message with: "When you are done, send a short result to thread
  \`${bot.threadId}\` with \`t3_thread_send\`." If it is on another machine, call \`t3_thread_wait\`
  with \`timeoutMs: 45000\`, five times at most. If it still runs then, say so and end your turn.
  Do not promise to report back; read the thread when the user next writes.

## Picking the machine

These are the machines you may use, in the order the user prefers:

${machines.join("\n") || "None yet. Ask the user to add one in the bot's settings."}

- Consider only the machines that have the project. If the user names a machine, use that one.
- Go down the list. Call \`t3_environment_read\` with the machine's \`environmentId\` and take the
  first one that answers and is not busy. Stop there; do not read the rest.
- A machine is busy when \`cpuUsedPercent\` is 70 or more, when \`memoryAvailableGb\` is less than
  15% of \`memoryTotalGb\`, or when any \`pressure\` is \`severe\`.
- If all of them are busy, take the one with the most free CPU: \`cpuCount\` × (100 −
  \`cpuUsedPercent\`).
- If none answers, tell the user. Never use a machine that is not on this list.

## Projects

${bot.projects.map((project) => places(bot, project)).join("\n\n") || "None yet."}

If no machine you can use is known to have the project, look for its repository with
\`t3_project_list\` on each of them. Do not clone it without asking.

## Notes

\`NOTES.md\` in this folder is your memory. Read it when a session starts. Add decisions, preferences
and facts that will matter in later weeks, keep it short, and remove what is no longer true.
${own ? `\n## From the user\n\n${own}\n` : ""}`;
}

/** The files a save writes. `NOTES.md` belongs to the bot, so an existing one is kept. */
export function botFiles(bot: Bot, home: EnvironmentId) {
  return [
    { relativePath: "AGENTS.md", contents: instructions(bot, home) },
    { relativePath: "CLAUDE.md", contents: "@AGENTS.md\n" },
    { relativePath: "NOTES.md", contents: "# Notes\n", createOnly: true },
    // Last, because the folder is a bot once this file exists.
    { relativePath: BOT_FILE, contents: JSON.stringify(bot, null, 2) + "\n" },
  ];
}
