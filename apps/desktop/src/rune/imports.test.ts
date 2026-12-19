import { EnvironmentId, ProjectId, type AgentSessionProjectCandidate } from "@t3tools/contracts";
import { expect, it } from "vite-plus/test";
import { scanRows } from "./imports.ts";

it("keeps server indices through grouping and excludes recognized clones from the initial selection", () => {
  const recent: AgentSessionProjectCandidate = {
    path: "/home/test/app",
    title: "App",
    threadCount: 4,
    lastActiveAt: "2026-10-28T00:00:00.000Z",
    sources: ["codex"],
    alreadyImported: false,
    git: { repository: "example/app", remoteKey: "git.example.org/example/app" },
  };
  const result = scanRows(
    {
      scannedAt: "2026-11-02T12:00:00.000Z",
      candidates: [
        { ...recent, path: "/home/testing/notes", git: null },
        {
          ...recent,
          path: "/home/test/other",
          git: { repository: null, remoteKey: null },
          alreadyImported: true,
        },
        recent,
        { ...recent, path: "/home/test/clone", lastActiveAt: "2026-10-29T00:00:00.000Z" },
      ],
    },
    EnvironmentId.make("machine"),
    {
      projects: [{ id: ProjectId.make("existing"), workspaceRoot: "/home/test/app/" }],
    },
    "/home/test",
  );
  expect(
    result.rows.map(({ index, path, suggested, known }) => [index, path, suggested, known]),
  ).toEqual([
    [2, "~/app", false, true],
    [3, "~/clone", true, false],
    [1, "~/other", false, true],
    [0, "/home/testing/notes", false, false],
  ]);
});
