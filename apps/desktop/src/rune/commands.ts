import {
  localSnoozeDate,
  localSnoozeTime,
  pickSnoozePreset,
  resolveCustomSnooze,
  resolveSnoozePresets,
} from "@t3tools/client-runtime/state/thread-settled";
import { createEnsureScratchCommand } from "@t3tools/client-runtime/state/projects";
import * as Cli from "./cli.ts";
import * as Editors from "./editors.ts";
import * as References from "./references.ts";
import * as PrivateInput from "./privateInput.ts";
import * as Library from "./library.ts";
import * as Providers from "./providers.ts";
import * as Browser from "./browserInput.ts";
import * as Network from "./network.ts";
import * as Moves from "./moves.ts";
import * as Peers from "./peers.ts";
import * as Tasks from "./tasks.ts";
import * as Workflows from "./workflows.ts";
import * as Preferences from "./preferences.ts";
import * as Imports from "./imports.ts";
import * as Linked from "./linked.ts";
import * as Devices from "./devices.ts";
import * as Connections from "./connections.ts";
import * as Rewind from "./rewind.ts";
import * as Checkpoints from "./checkpoints.ts";
import * as Queued from "./queue.ts";
import * as Catalog from "./catalog.ts";
import * as Composer from "./composerContext.ts";
import * as ReferenceChoices from "./referenceChoices.ts";
import { remapComposerContextAttachments } from "@t3tools/shared/composerContextReferences";
import * as Completions from "./completions.ts";
import * as Attachments from "./attachments.ts";
import type { Clients } from "./clients.ts";
import * as Forge from "./forge.ts";
import * as Review from "./review.ts";
import * as ServerUpdate from "./serverUpdate.ts";
import * as ProjectScripts from "./projectScripts.ts";
import * as Bots from "./bots.ts";
import * as Keybindings from "./keybindings.ts";
import * as McpServers from "./mcpServers.ts";
import * as StorageSettings from "./storageSettings.ts";
import * as Diagnostics from "./diagnostics.ts";
import * as Usage from "./usage.ts";
import * as Media from "./media.ts";
import * as Files from "./files.ts";
import * as FileLinks from "./fileLinks.ts";
import * as Terminal from "./terminal.ts";
import * as Operations from "@t3tools/client-runtime/operations";
import {
  runEnvironmentCommand,
  runEnvironmentRpcCommand,
} from "@t3tools/client-runtime/state/runtime";
import { resolveLatestMergeBackRun } from "@t3tools/client-runtime/state/thread-workflows";
import { resolveMergeBackTargetThreadId } from "@t3tools/client-runtime/state/thread-relationships";
import {
  ProjectCreateFromThreadInput,
  ProjectCreateNewInput,
  ThreadWorkspaceDestination,
  type ChatAttachment,
  EnvironmentId,
  PROVIDER_SEND_TURN_MAX_ATTACHMENTS,
  PROVIDER_SEND_TURN_MAX_INPUT_CHARS,
  GitRefName,
  MessageId,
  ModelSelection,
  NodeId,
  ORCHESTRATION_V2_WS_METHODS,
  ProjectId,
  ProviderApprovalDecision,
  ProviderInteractionMode,
  ProviderUserInputAnswers,
  RunId,
  RuntimeMode,
  RuntimeRequestId,
  ThreadId,
  TurnItemId,
  ThreadGroup,
  ThreadTag,
  TrimmedNonEmptyString,
} from "@t3tools/contracts";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import { fileBasename, isHostPath, normalizeProjectPathForDispatch } from "@t3tools/shared/path";
import * as Schema from "effect/Schema";
import * as SecureRandom from "effect/crypto/SecureRandom";

const ThreadCommand = Schema.Struct({
  action: Schema.Literals([
    "archive",
    "unarchive",
    "pin",
    "unpin",
    "settle",
    "unsettle",
    "visit",
    "unread",
    "stop",
    "unsnooze",
    "resume",
    "sideChat",
    "restartSession",
    "deleteThread",
    "regenerateTitle",
  ]),
  threadId: ThreadId,
});
const Send = Schema.Struct({
  action: Schema.Literal("send"),
  threadId: Schema.NullOr(ThreadId),
  draftId: Schema.optionalKey(ThreadId),
  projectId: ProjectId,
  text: Schema.String.check(Schema.isMaxLength(PROVIDER_SEND_TURN_MAX_INPUT_CHARS)),
  context: Schema.optionalKey(Composer.Draft),
  attachments: Schema.optionalKey(
    Schema.Array(Attachments.Source).check(Schema.isMaxLength(PROVIDER_SEND_TURN_MAX_ATTACHMENTS)),
  ),
  modelSelection: ModelSelection,
  freshContext: Schema.optionalKey(Schema.Boolean),
  cwd: Schema.optionalKey(TrimmedNonEmptyString),
  runtimeMode: RuntimeMode,
  interactionMode: ProviderInteractionMode,
  dispatch: Schema.Literals(["auto", "queue", "steer", "restart"]),
  worktree: Schema.optionalKey(
    Schema.Struct({
      projectCwd: TrimmedNonEmptyString,
      baseBranch: Schema.optionalKey(TrimmedNonEmptyString),
      branch: Schema.optionalKey(TrimmedNonEmptyString),
      startFromOrigin: Schema.optionalKey(Schema.Boolean),
    }),
  ),
}).check(
  Schema.makeFilter(
    ({ text, attachments }) => text.trim().length > 0 || (attachments?.length ?? 0) > 0,
  ),
);
const Command = Schema.Union([
  Connections.Command,
  Network.Command,
  Cli.Command,
  Editors.Command,
  Browser.Command,
  Providers.Command,
  Library.Command,
  PrivateInput.Command,
  References.Command,
  Moves.Command,
  Peers.Command,
  Tasks.Command,
  Workflows.Command,
  Preferences.Command,
  Imports.Command,
  Linked.Command,
  Devices.Command,
  Terminal.Command,
  Media.Command,
  Files.Command,
  FileLinks.Command,
  Forge.Command,
  Review.Command,
  ServerUpdate.Command,
  ProjectScripts.Command,
  Bots.Command,
  Keybindings.Command,
  McpServers.Command,
  StorageSettings.Command,
  Diagnostics.Command,
  Usage.Command,
  Catalog.Command,
  Queued.Command,
  Checkpoints.Command,
  Rewind.Command,
  Completions.Command,
  Attachments.Drop,
  Schema.Struct({ action: Schema.Literal("createProject"), input: ProjectCreateNewInput }),
  Schema.Struct({ action: Schema.Literal("promote"), input: ProjectCreateFromThreadInput }),
  Schema.Struct({
    action: Schema.Literal("relocate"),
    input: Schema.Struct({ threadId: ThreadId, target: ThreadWorkspaceDestination }),
  }),
  Schema.Struct({ action: Schema.Literal("ensureScratch") }),
  Schema.Struct({
    action: Schema.Literal("declineReport"),
    threadId: ThreadId,
    itemId: TurnItemId,
  }),
  Schema.Struct({
    action: Schema.Literal("createThread"),
    projectId: ProjectId,
    title: TrimmedNonEmptyString,
    modelSelection: ModelSelection,
  }),
  Schema.Struct({ action: Schema.Literal("openClient") }),
  Schema.Struct({ action: Schema.Literal("cancelPairing"), linkId: TrimmedNonEmptyString }),
  Schema.Struct({ action: Schema.Literal("release"), watchId: Schema.Int }),
  Schema.Struct({
    action: Schema.Literal("select"),
    threadId: Schema.NullOr(ThreadId),
    projectId: Schema.optionalKey(ProjectId),
  }),
  Schema.Struct({
    action: Schema.Literal("addProject"),
    path: TrimmedNonEmptyString.check(Schema.makeFilter(isHostPath)),
  }),
  Schema.Struct({
    action: Schema.Literal("project"),
    projectId: ProjectId,
    title: Schema.optionalKey(TrimmedNonEmptyString),
    pinned: Schema.optionalKey(Schema.Boolean),
    archived: Schema.optionalKey(Schema.Boolean),
  }),
  ThreadCommand,
  Schema.Struct({
    action: Schema.Literal("mergeBack"),
    threadId: ThreadId,
    targetThreadId: ThreadId,
    runId: RunId,
  }),
  Schema.Struct({ action: Schema.Literal("stopChild"), threadId: ThreadId, subagentId: NodeId }),
  Schema.Struct({ action: Schema.Literal("branch"), threadId: ThreadId, branch: GitRefName }),
  Schema.Struct({
    action: Schema.Literal("history"),
    threadId: ThreadId,
    throughEntryId: Schema.optionalKey(TrimmedNonEmptyString),
    gapSeamItemId: Schema.optionalKey(TrimmedNonEmptyString),
    workAnchorId: Schema.optionalKey(TrimmedNonEmptyString),
    runId: Schema.optionalKey(Schema.NullOr(RunId)),
  }),
  Schema.Struct({
    action: Schema.Literal("rename"),
    threadId: ThreadId,
    title: TrimmedNonEmptyString,
  }),
  Schema.Struct({ action: Schema.Literal("snoozeOptions") }),
  Schema.Struct({
    action: Schema.Literal("snooze"),
    threadId: ThreadId,
    choice: Schema.Union([
      Schema.Struct({
        mode: Schema.Literal("preset"),
        id: Schema.String,
        label: Schema.String,
        whenLabel: Schema.String,
        snoozedUntil: Schema.String,
      }),
      Schema.Struct({ mode: Schema.Literal("date"), date: Schema.String, time: Schema.String }),
      Schema.Struct({
        mode: Schema.Literal("duration"),
        amount: Schema.String,
        unit: Schema.Literals(["minutes", "hours", "days"]),
      }),
    ]),
  }),
  Schema.Struct({
    action: Schema.Literal("tag"),
    threadId: ThreadId,
    tag: ThreadTag,
    tagged: Schema.Boolean,
  }),
  Schema.Struct({
    action: Schema.Literal("group"),
    threadId: ThreadId,
    group: Schema.NullOr(ThreadGroup),
    expectedGroup: Schema.NullOr(ThreadGroup),
  }),
  Schema.Struct({ action: Schema.Literal("groupsEnabled"), enabled: Schema.Boolean }),
  Schema.Struct({ action: Schema.Literal("fork"), threadId: ThreadId, runId: RunId }),
  Schema.Struct({
    action: Schema.Literal("approve"),
    threadId: ThreadId,
    requestId: RuntimeRequestId,
    decision: ProviderApprovalDecision,
    feedback: Schema.optionalKey(TrimmedNonEmptyString),
  }),
  Schema.Struct({
    action: Schema.Literal("answer"),
    threadId: ThreadId,
    requestId: RuntimeRequestId,
    answers: ProviderUserInputAnswers,
  }),
  Schema.Struct({
    action: Schema.Literal("dismiss"),
    threadId: ThreadId,
    requestId: RuntimeRequestId,
  }),
  Schema.Struct({
    action: Schema.Literal("setMode"),
    threadId: ThreadId,
    runtimeMode: RuntimeMode,
  }),
  Schema.Struct({
    action: Schema.Literal("setInteraction"),
    threadId: ThreadId,
    interactionMode: ProviderInteractionMode,
  }),
  Send,
]);

const address = { id: Schema.Int, windowId: Schema.optionalKey(Schema.Int) };
const Request = Schema.Struct({
  ...address,
  environmentId: Schema.optionalKey(EnvironmentId),
  command: Command,
});
export type Request = typeof Request.Type;
export const decodeId = Schema.decodeUnknownOption(Schema.fromJsonString(Schema.Struct(address)));
export const decode = Schema.decodeUnknownOption(Schema.fromJsonString(Request));

const execute = Effect.fn("Armada.command")(function* (
  command: Exclude<
    typeof Command.Type,
    {
      action:
        | "connections"
        | "snoozeOptions"
        | "declineReport"
        | "groupsEnabled"
        | "select"
        | "history"
        | "terminal"
        | "browser"
        | "devices"
        | "network"
        | "cli"
        | "editors"
        | "providerSettings"
        | "library"
        | "preferences"
        | "imports"
        | "privateInput"
        | "reference"
        | "release"
        | "files"
        | "forge"
        | "review"
        | "catalog"
        | "rewind"
        | "checkpointDiff"
        | "queue"
        | "complete"
        | "prepareDrop"
        | "attachment"
        | "filePreview"
        | "toolImage"
        | "inlineImage"
        | "openPath"
        | "exportPlan"
        | "createProject"
        | "promote"
        | "relocate"
        | "ensureScratch"
        | "openClient"
        | "cancelPairing";
    }
  >,
  attachments: ReadonlyArray<ChatAttachment>,
  clients: Clients,
  message: Composer.Message | undefined,
) {
  const random = yield* SecureRandom.SecureRandom;
  switch (command.action) {
    case "createThread": {
      const threadId = ThreadId.make(yield* random.uuidV4());
      yield* Operations.createThread({
        threadId,
        projectId: command.projectId,
        modelSelection: command.modelSelection,
        title: command.title,
        runtimeMode: "approval-required",
        interactionMode: "default",
        branch: null,
        worktreePath: null,
      });
      return { threadId };
    }
    case "addProject": {
      const workspaceRoot = normalizeProjectPathForDispatch(command.path);
      const projectId = ProjectId.make(yield* random.uuidV4());
      yield* Operations.createProject({
        projectId,
        title: fileBasename(workspaceRoot) || workspaceRoot,
        workspaceRoot,
      });
      return { projectId };
    }
    case "project":
      yield* Operations.updateProject(command);
      break;
    case "branch":
      yield* Operations.updateThreadMetadata({
        threadId: command.threadId,
        branch: command.branch,
      });
      break;
    case "rename":
      yield* Operations.updateThreadMetadata({ threadId: command.threadId, title: command.title });
      break;
    case "visit":
      yield* Operations.visitThread({
        threadId: command.threadId,
        visitedAt: DateTime.formatIso(yield* DateTime.now),
        opened: true,
      });
      break;
    case "unread":
      yield* Operations.markThreadUnread(command);
      break;
    case "pin":
      yield* Operations.pinThread(command);
      break;
    case "unpin":
      yield* Operations.unpinThread(command);
      break;
    case "settle":
      yield* Operations.settleThread(command);
      break;
    case "unsettle":
      yield* Operations.unsettleThread({ ...command, reason: "user" });
      break;
    case "snooze": {
      const now = DateTime.toDateUtc(yield* DateTime.now);
      const { choice, threadId } = command;
      const settings = clients.registry.get(
        clients.server.settingsValueAtom(clients.environmentId),
      );
      const snoozedUntil =
        choice.mode === "preset"
          ? pickSnoozePreset({
              now,
              id: choice.id,
              ...(settings ? { presets: settings.snoozePresets } : {}),
              shown: [choice],
            })?.snoozedUntil
          : resolveCustomSnooze(choice, now);
      if (!snoozedUntil) return { error: "Choose a valid date and time in the future." };
      yield* Operations.snoozeThread({ threadId, snoozedUntil });
      break;
    }
    case "tag":
      yield* Operations.setThreadTag(command);
      break;
    case "group":
      yield* Operations.setThreadGroup(command);
      break;
    case "regenerateTitle":
      yield* Operations.updateThreadMetadata({ threadId: command.threadId, regenerateTitle: true });
      break;
    case "deleteThread":
      yield* Operations.deleteThread(command);
      break;
    case "unsnooze":
      yield* Operations.unsnoozeThread({ ...command, reason: "user" });
      break;
    case "archive":
      yield* Operations.archiveThread(command);
      break;
    case "unarchive":
      yield* Operations.unarchiveThread(command);
      break;
    case "setMode":
      yield* Operations.setThreadRuntimeMode(command);
      break;
    case "setInteraction":
      yield* Operations.setThreadInteractionMode(command);
      break;
    case "restartSession":
      yield* Operations.stopThreadSession(command);
      break;
    case "mergeBack": {
      yield* Operations.mergeThreadBack({
        sourceThreadId: command.threadId,
        targetThreadId: command.targetThreadId,
        runId: command.runId,
      });
      break;
    }
    case "stopChild":
    case "stop":
      yield* Operations.interruptThreadTurn(command);
      break;
    case "resume":
      yield* Operations.resumeThreadQueue(command);
      break;
    case "approve":
      yield* Operations.respondToThreadApproval(command);
      break;
    case "answer":
      yield* Operations.respondToThreadUserInput(command);
      break;
    case "dismiss":
      yield* Operations.dismissThreadUserInput(command);
      break;
    case "fork":
    case "sideChat": {
      const threadId = ThreadId.make(yield* random.uuidV4());
      const source = { sourceThreadId: command.threadId, targetThreadId: threadId };
      if (command.action === "fork")
        yield* Operations.forkThreadFromRun({ ...source, runId: command.runId });
      else yield* Operations.forkSideChat(source);
      return { threadId };
    }
    case "send": {
      const { modelSelection, interactionMode, runtimeMode, projectId } = command;
      const context = remapComposerContextAttachments(
        message?.context,
        (command.attachments ?? []).map(({ localId }) => ({ id: localId })),
        attachments,
      );
      const threadId = command.threadId ?? command.draftId ?? ThreadId.make(yield* random.uuidV4());
      const messageId = MessageId.make(yield* random.uuidV4());
      const title = Operations.deriveThreadTitleSeed({ text: command.text, attachments });
      const launch =
        command.threadId === null
          ? {
              bootstrap: {
                createThread: {
                  projectId,
                  title,
                  modelSelection,
                  interactionMode,
                  runtimeMode,
                  branch: null,
                  worktreePath: null,
                  createdAt: DateTime.formatIso(yield* DateTime.now),
                },
                ...(command.worktree === undefined ? {} : { prepareWorktree: command.worktree }),
              },
            }
          : {};
      yield* Operations.startThreadTurn({
        threadId,
        modelSelection,
        interactionMode,
        runtimeMode,
        message: {
          messageId,
          role: "user",
          text: message?.text ?? command.text.trim(),
          attachments,
          ...(context ? { context } : {}),
        },
        dispatchMode:
          command.freshContext && (command.dispatch === "steer" || command.dispatch === "restart")
            ? "queue"
            : command.dispatch,
        ...(command.freshContext && command.threadId !== null ? { freshContext: true } : {}),
        ...launch,
      });
      return { threadId };
    }
  }
  return {};
});

export const run = Effect.fn("Armada.run")(function* (
  clients: Clients,
  command:
    | Parameters<typeof execute>[0]
    | Extract<
        typeof Command.Type,
        {
          action:
            | "snoozeOptions"
            | "declineReport"
            | "groupsEnabled"
            | "ensureScratch"
            | "createProject"
            | "promote"
            | "relocate";
        }
      >,
) {
  const { environmentId, registry, server } = clients;
  if (command.action === "createProject") {
    return yield* clients.projects.createNew.run(registry, { environmentId, input: command.input });
  }
  if (command.action === "promote") {
    yield* clients.projects.createFromThread.run(registry, { environmentId, input: command.input });
    return {};
  }
  if (command.action === "relocate") {
    yield* clients.projects.moveThreadWorkspace.run(registry, {
      environmentId,
      input: command.input,
    });
    return {};
  }
  if (command.action === "ensureScratch") {
    return yield* createEnsureScratchCommand(clients.runtime).run(registry, {
      environmentId,
      input: {},
    });
  }
  if (command.action === "mergeBack") {
    const current = yield* runEnvironmentRpcCommand(
      clients.environmentId,
      ORCHESTRATION_V2_WS_METHODS.getThreadProjection,
      { threadId: command.threadId, fields: ["runs"], acceptPrunedOffWindowMessages: true },
    );
    if (
      resolveMergeBackTargetThreadId(current) !== command.targetThreadId ||
      resolveLatestMergeBackRun(current)?.id !== command.runId
    ) {
      return { error: "The conversation changed. Review the latest reply before merging." };
    }
  }
  if (command.action === "snoozeOptions") {
    const settings = registry.get(server.settingsValueAtom(environmentId));
    const now = DateTime.toDateUtc(yield* DateTime.now);
    const presets = resolveSnoozePresets(now, settings ? { presets: settings.snoozePresets } : {});
    return { snooze: { presets, date: localSnoozeDate(now), time: localSnoozeTime(now) } };
  }
  if (command.action === "declineReport") {
    yield* server.answerFeedbackRequest.run(registry, {
      environmentId,
      input: {
        threadId: command.threadId,
        turnItemId: command.itemId,
        answer: "decline",
      },
    });
    return {};
  }
  if (command.action === "groupsEnabled") {
    yield* server.updateSettings.run(registry, {
      environmentId,
      input: { patch: { threadGroupsEnabled: command.enabled } },
    });
    return {};
  }
  const random = yield* SecureRandom.SecureRandom;
  const message =
    command.action === "send" ? Composer.compose(command.text, command.context) : undefined;
  if (Composer.isInvalid(message)) return yield* message;
  if (message?.context) yield* ReferenceChoices.check(clients, message);
  const attachments =
    command.action === "send" && command.attachments?.length
      ? yield* Attachments.upload(clients, command.attachments)
      : [];
  return yield* runEnvironmentCommand(
    clients.environmentId,
    execute(
      command.action === "send"
        ? {
            ...command,
            modelSelection: Catalog.forSend(
              clients.registry.get(clients.server.providersValueAtom(clients.environmentId)) ?? [],
              command.modelSelection,
              command.cwd,
            ),
          }
        : command,
      attachments,
      clients,
      message,
    ).pipe(Effect.provideService(SecureRandom.SecureRandom, random)),
  );
}, Effect.scoped);
