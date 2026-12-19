// oxlint-disable effecttsgo/node-builtin-import -- Builds a throwaway T3 home with live SQLite handles and compares its files byte for byte.
import * as NodeCrypto from "node:crypto";
import * as NodeFS from "node:fs";
import * as NodePath from "node:path";
import * as NodeSqlite from "node:sqlite";

import * as NodeServices from "@effect/platform-node/NodeServices";
import { assert, it } from "@effect/vitest";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";

import { bringOver, offer } from "./carryOver.ts";

const SCHEMA = `PRAGMA journal_mode = WAL;
  CREATE TABLE projection_projects (project_id TEXT PRIMARY KEY, workspace_root TEXT NOT NULL, deleted_at TEXT);
  CREATE TABLE orchestration_v2_projection_threads (thread_id TEXT PRIMARY KEY, project_id TEXT NOT NULL, archived_at TEXT, deleted_at TEXT);`;

const database = (home: string, sql: string) => {
  NodeFS.mkdirSync(NodePath.join(home, "userdata"), { recursive: true });
  const db = new NodeSqlite.DatabaseSync(NodePath.join(home, "userdata", "statev2.sqlite"));
  db.exec(SCHEMA + sql);
  return db;
};

const write = (root: string, files: Record<string, string>) => {
  for (const [relative, text] of Object.entries(files)) {
    NodeFS.mkdirSync(NodePath.dirname(NodePath.join(root, relative)), { recursive: true });
    NodeFS.writeFileSync(NodePath.join(root, relative), text);
  }
};

// The -shm file is SQLite's shared read index: every reader, the T3 server's own included, writes it.
const contents = (root: string) =>
  Object.fromEntries(
    NodeFS.readdirSync(root, { recursive: true, encoding: "utf8" })
      .filter((relative) => NodeFS.statSync(NodePath.join(root, relative)).isFile())
      .toSorted()
      .map((relative) => [
        relative,
        relative.endsWith("-shm")
          ? ""
          : NodeCrypto.hash("sha256", NodeFS.readFileSync(NodePath.join(root, relative))),
      ]),
  );

const rows = (home: string) => {
  const db = new NodeSqlite.DatabaseSync(NodePath.join(home, "userdata", "statev2.sqlite"), {
    readOnly: true,
  });
  try {
    return db.prepare("SELECT thread_id FROM orchestration_v2_projection_threads").all();
  } finally {
    db.close();
  }
};

const homes = Effect.fn(function* () {
  const fs = yield* FileSystem.FileSystem;
  const home = yield* fs.makeTempDirectoryScoped({ prefix: "armada-carry-" });
  return {
    home,
    source: NodePath.join(home, ".t3"),
    armadaHome: NodePath.join(home, ".armada"),
    bootstrapRoot: undefined,
  };
});

it.layer(NodeServices.layer)("carry over", (it) => {
  it.effect("copies a running or stopped T3 app's data and leaves its files unchanged", () =>
    Effect.gen(function* () {
      const input = yield* homes();
      const writer = database(
        input.source,
        `PRAGMA wal_autocheckpoint = 0;
         INSERT INTO projection_projects VALUES ('p', '/work/app', NULL);
         INSERT INTO orchestration_v2_projection_threads VALUES ('in-wal', 'p', NULL, NULL);`,
      );
      write(input.source, {
        "userdata/settings.json": '{ "worktreesDirectory": "~/.t3/worktrees", "theme": "dark" }',
        "userdata/keybindings.json": "[]",
        "userdata/secrets/provider-auth-abc.bin": "token",
        "userdata/secrets/cloud-relay-url.bin": "relay",
        "userdata/secrets/server-signing-key.bin": "key",
        "userdata/attachments/t/image.png": "png",
        "userdata/environment-id": "t3-env",
        "userdata/logs/server.log": "log",
        "workflows/review.yml": "name: review",
        "worktrees/app/feature/file": "work",
      });
      const before = contents(input.source);
      assert.include(Object.keys(before).join(), "statev2.sqlite-wal");

      assert.deepEqual(yield* bringOver(input), { projects: 1, threads: 1 });
      assert.deepEqual(contents(input.source), before);
      const armada = contents(input.armadaHome);
      assert.deepEqual(rows(input.armadaHome), [{ thread_id: "in-wal" }]);
      assert.deepEqual(
        Object.keys(armada).filter((relative) => !relative.endsWith("server-owner.sqlite")),
        [
          "userdata/attachments/t/image.png",
          "userdata/keybindings.json",
          "userdata/secrets/provider-auth-abc.bin",
          "userdata/settings.json",
          "userdata/statev2.sqlite",
          "workflows/review.yml",
        ],
      );
      assert.notInclude(
        NodeFS.readFileSync(NodePath.join(input.armadaHome, "userdata/settings.json"), "utf8"),
        "worktreesDirectory",
      );

      writer.close();
      const stopped = contents(input.source);
      assert.notInclude(Object.keys(stopped).join(), "statev2.sqlite-wal");
      const again = { ...input, armadaHome: NodePath.join(input.home, "again") };
      yield* bringOver(again);
      assert.deepEqual(contents(input.source), stopped);
      assert.deepEqual(rows(again.armadaHome), [{ thread_id: "in-wal" }]);
    }),
  );

  it.effect("leaves Armada's data as it was when a copy fails", () =>
    Effect.gen(function* () {
      const input = yield* homes();
      const history = `CREATE TABLE effect_sql_migrations (migration_id INTEGER, name TEXT);
        INSERT INTO effect_sql_migrations VALUES (12, 'Local'), (55, 'OrchestrationV2');`;
      const source = database(input.source, history);
      source.exec("INSERT INTO effect_sql_migrations VALUES (56, 'Newer')");
      source.close();
      write(input.source, { "userdata/secrets/provider-auth-abc.bin": "t3" });
      database(input.armadaHome, history.replace("'Local'", "'Fork'")).close();
      write(input.armadaHome, {
        "userdata/settings.json": "{}",
        "userdata/secrets/provider-auth-abc.bin": "armada",
        "userdata/server-owner.sqlite": "",
      });
      yield* offer(input);
      const before = contents(input.armadaHome);

      const newer = yield* Effect.flip(bringOver(input));
      assert.include(newer.message, "Armada's server cannot open");
      assert.deepEqual(contents(input.armadaHome), before);
      const older = new NodeSqlite.DatabaseSync(
        NodePath.join(input.source, "userdata/statev2.sqlite"),
      );
      older.exec("DELETE FROM effect_sql_migrations WHERE migration_id = 56");
      older.close();

      const secrets = NodePath.join(input.armadaHome, "userdata", "secrets");
      NodeFS.chmodSync(secrets, 0o500);
      const blocked = yield* Effect.flip(bringOver(input));
      NodeFS.chmodSync(secrets, 0o700);
      assert.include(blocked.message, "Armada kept its own data");
      assert.deepEqual(contents(input.armadaHome), before);

      NodeFS.writeFileSync(NodePath.join(input.source, "userdata", "statev2.sqlite"), "not sqlite");
      const unreadable = yield* Effect.flip(bringOver(input));
      assert.include(unreadable.message, "Could not read the T3 Code database");
      assert.deepEqual(contents(input.armadaHome), before);
      assert.deepEqual(NodeFS.readdirSync(input.armadaHome), ["userdata"]);
    }),
  );

  it.effect("offers T3 data only while Armada has no projects or threads of its own", () =>
    Effect.gen(function* () {
      const input = yield* homes();
      assert.isNull(yield* offer(input), "no T3 database");
      database(input.source, "").close();
      assert.equal(yield* offer(input), input.source, "no Armada database yet");
      assert.isNull(yield* offer({ ...input, armadaHome: input.source }), "the same home");

      const armada = database(
        input.armadaHome,
        `INSERT INTO projection_projects VALUES ('dev', '/repo', NULL), ('gone', '/old', '2026-01-01');
         INSERT INTO orchestration_v2_projection_threads VALUES ('welcome', 'dev', NULL, NULL),
           ('removed', 'gone', NULL, '2026-01-01');`,
      );
      const dev = { ...input, bootstrapRoot: "/repo" };
      assert.equal(yield* offer(dev), input.source, "only the dev bootstrap project");
      assert.isNull(yield* offer(input), "a bundled app has no bootstrap project");

      armada.exec(
        "INSERT INTO orchestration_v2_projection_threads VALUES ('t', 'gone', '2026', NULL)",
      );
      assert.isNull(yield* offer(dev), "an archived thread outside the bootstrap project");
      armada.exec("DELETE FROM orchestration_v2_projection_threads WHERE thread_id = 't'");
      armada.exec("INSERT INTO projection_projects VALUES ('own', '/own', NULL)");
      assert.isNull(yield* offer(dev), "a project of its own");
      armada.close();
    }),
  );
});
