import { describe, expect, it } from "vite-plus/test";

import {
  buildProjectScript,
  nextProjectScriptId,
  projectScriptInput,
  releaseClaimedRoles,
} from "./projectScripts.ts";

describe("projectScripts helpers", () => {
  it("slugifies and dedupes project script ids", () => {
    expect(nextProjectScriptId("Run Tests", [])).toBe("run-tests");
    expect(nextProjectScriptId("Run Tests", ["run-tests"])).toBe("run-tests-2");
    expect(nextProjectScriptId("!!!", [])).toBe("script");
  });

  it("moves the setup and settle roles to the script that claims them", () => {
    const input = {
      name: "Next",
      command: "true",
      icon: "play",
      waitForSetup: false,
      previewUrl: null,
      autoOpenPreview: false,
    } as const;
    const holder = {
      id: "holder",
      name: "Holder",
      command: "true",
      icon: "play" as const,
      runOnWorktreeCreate: true,
      runOnSettle: true,
    };

    expect(
      releaseClaimedRoles(holder, { ...input, runOnWorktreeCreate: false, runOnSettle: true }),
    ).toMatchObject({ runOnWorktreeCreate: true, runOnSettle: false });
    expect(
      releaseClaimedRoles(holder, { ...input, runOnWorktreeCreate: true, runOnSettle: false }),
    ).toMatchObject({ runOnWorktreeCreate: false, runOnSettle: true });
    expect(
      releaseClaimedRoles(holder, { ...input, runOnWorktreeCreate: false, runOnSettle: false }),
    ).toBe(holder);
  });

  it("keeps the fields an editor does not show when it saves a script back", () => {
    const script = {
      id: "dev",
      name: "Dev",
      command: "vp dev",
      icon: "play" as const,
      runOnWorktreeCreate: true,
      async: false,
      runOnSettle: true,
      stopOnSettle: true,
      previewUrl: "http://localhost:5173",
      autoOpenPreview: true,
    };
    expect(buildProjectScript("dev", projectScriptInput(script))).toEqual(script);
    expect(
      buildProjectScript("dev", { ...projectScriptInput(script), name: "Serve", icon: "build" }),
    ).toEqual({ ...script, name: "Serve", icon: "build" });
  });
});
