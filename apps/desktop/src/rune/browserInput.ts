import type { PreviewStreamInput } from "@t3tools/client-runtime/preview/server-browser-stream";
import {
  PreviewAdjustInput,
  PreviewInspectInput,
  PreviewCloseInput,
  PreviewOpenInput,
  PreviewRenderedViewportSize,
  PreviewTabId,
  PreviewViewportSetting,
  ThreadId,
  TrimmedNonEmptyString,
} from "@t3tools/contracts";
import * as Schema from "effect/Schema";

const point = { x: Schema.Finite, y: Schema.Finite, modifiers: Schema.Int };
const text = Schema.String.check(Schema.isMaxLength(1_000_000));
const Input = Schema.Union([
  PreviewInspectInput,
  Schema.Struct({ type: Schema.Literals(["takeControl", "releaseControl", "stopLoading"]) }),
  Schema.Struct({
    type: Schema.Literal("reload"),
    ignoreCache: Schema.optionalKey(Schema.Boolean),
  }),
  Schema.Struct({ type: Schema.Literal("history"), delta: Schema.Literals([-1, 1]) }),
  Schema.Struct({
    type: Schema.Literal("navigate"),
    url: TrimmedNonEmptyString.check(Schema.isMaxLength(2048)),
  }),
  Schema.Struct({ type: Schema.Literal("viewport"), setting: PreviewViewportSetting }),
  Schema.Struct({ type: Schema.Literal("resize"), ...PreviewRenderedViewportSize.fields }),
  Schema.Struct({
    type: Schema.Literal("mouse"),
    ...point,
    action: Schema.Literals(["move", "down", "up"]),
    button: Schema.Literals(["none", "left", "middle", "right"]),
    buttons: Schema.Int,
    clickCount: Schema.Int,
  }),
  Schema.Struct({
    type: Schema.Literal("wheel"),
    ...point,
    deltaX: Schema.Finite,
    deltaY: Schema.Finite,
  }),
  Schema.Struct({
    type: Schema.Literal("key"),
    action: Schema.Literals(["down", "up"]),
    key: Schema.String,
    code: Schema.String,
    keyCode: Schema.optionalKey(Schema.Int),
    text: Schema.optionalKey(text),
    modifiers: Schema.Int,
  }),
  Schema.Struct({ type: Schema.Literal("text"), text }),
  Schema.Struct({
    type: Schema.Literal("dialog"),
    accept: Schema.Boolean,
    promptText: Schema.optionalKey(text),
    authChallengeId: Schema.optionalKey(Schema.String),
    username: Schema.optionalKey(text),
    password: Schema.optionalKey(text),
  }),
  Schema.Struct({ type: Schema.Literal("selectMenu"), id: Schema.String, index: Schema.Int }),
]) satisfies Schema.Schema<PreviewStreamInput>;

const viewing = { watchId: Schema.Int };
const Request = Schema.Union([
  Schema.Struct({
    type: Schema.Literal("openFile"),
    threadId: ThreadId,
    path: Schema.NonEmptyString,
    cwd: Schema.NullOr(Schema.NonEmptyString),
  }),
  Schema.Struct({ type: Schema.Literal("open"), input: PreviewOpenInput }),
  Schema.Struct({ type: Schema.Literal("close"), input: PreviewCloseInput }),
  Schema.Struct({ type: Schema.Literal("adjust"), input: PreviewAdjustInput }),
  Schema.Struct({ type: Schema.Literal("servers") }),
  Schema.Struct({
    type: Schema.Literal("attach"),
    threadId: ThreadId,
    tabId: PreviewTabId,
    ...PreviewRenderedViewportSize.fields,
  }),
  Schema.Struct({
    type: Schema.Literal("view"),
    ...viewing,
    ...PreviewRenderedViewportSize.fields,
  }),
  Schema.Struct({ type: Schema.Literal("pause"), ...viewing, paused: Schema.Boolean }),
  Schema.Struct({ type: Schema.Literal("input"), ...viewing, input: Input }),
  Schema.Struct({ type: Schema.Literal("painted"), ...viewing, sequence: Schema.Int }),
  Schema.Struct({
    type: Schema.Literal("download"),
    ...viewing,
    downloadId: Schema.Int,
    destination: TrimmedNonEmptyString,
  }),
  Schema.Struct({
    type: Schema.Literal("upload"),
    ...viewing,
    chooserId: Schema.Int,
    paths: Schema.Array(TrimmedNonEmptyString).check(Schema.isMaxLength(20)),
  }),
]);

export type Request = typeof Request.Type;
export const Command = Schema.Struct({ action: Schema.Literal("browser"), request: Request });
