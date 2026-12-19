import * as NodeSqlite from "node:sqlite";
import * as NodeURL from "node:url";

import { fromJsonStringPretty, fromLenientJson } from "@t3tools/shared/schemaJson";
import * as Clock from "effect/Clock";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as Option from "effect/Option";
import * as Path from "effect/Path";
import * as Schedule from "effect/Schedule";
import * as Schema from "effect/Schema";

export class CarryOverError extends Schema.TaggedError<CarryOverError>()("CarryOverError", {
  message: Schema.String,
}) {}

class HomeBusy extends Schema.TaggedError<HomeBusy>()("HomeBusy", {}) {}

export interface Homes {
  readonly home: string;
  readonly armadaHome: string;
  /** The folder the dev server bootstraps a project for; its project and threads do not count as data. */
  readonly bootstrapRoot: string | undefined;
}

const DATABASE = "userdata/statev2.sqlite";
const COPIED = [
  "userdata/keybindings.json",
  "userdata/attachments",
  "userdata/themes",
  "workflows",
];
// T3 Connect and relay credentials and the keys that sign a server's sessions and links belong to one install.
const isInstallSecret = (name: string) =>
  !name.endsWith(".bin") ||
  name.startsWith("cloud-") ||
  name.endsWith("-signing-key.bin") ||
  name === "environment-uptime.bin";
const WORKTREE_SETTINGS = new Set(["worktreesDirectory", "previousWorktreesDirectories"]);

const TABLES = `SELECT COUNT(*) AS n FROM sqlite_master WHERE type = 'table'
  AND name IN ('projection_projects', 'orchestration_v2_projection_threads')`;
const OWNED = `SELECT
  (SELECT COUNT(*) FROM projection_projects WHERE deleted_at IS NULL AND workspace_root IS NOT ?1) +
  (SELECT COUNT(*) FROM orchestration_v2_projection_threads WHERE deleted_at IS NULL AND project_id NOT IN
    (SELECT project_id FROM projection_projects WHERE deleted_at IS NULL AND workspace_root IS ?1)) AS n`;
const COUNTS = `SELECT
  (SELECT COUNT(*) FROM projection_projects WHERE deleted_at IS NULL) AS projects,
  (SELECT COUNT(*) FROM orchestration_v2_projection_threads WHERE deleted_at IS NULL) AS threads`;

// Armada's server refuses a database that recorded an orchestration V2 migration it does not
// know by id and name; its own database holds every migration its build has.
const MIGRATIONS = `SELECT migration_id || '_' || name AS id FROM effect_sql_migrations
  WHERE migration_id >= 55`;
const HAS_MIGRATIONS = `SELECT 1 AS n FROM sqlite_master
  WHERE type = 'table' AND name = 'effect_sql_migrations'`;
const migrations = (db: NodeSqlite.DatabaseSync) =>
  db.prepare(HAS_MIGRATIONS).get() === undefined
    ? undefined
    : new Set(
        db
          .prepare(MIGRATIONS)
          .all()
          .map((row) => String(row.id)),
      );

const failure = (message: string) => () => new CarryOverError({ message });

const query = <A>(database: string | URL, read: (db: NodeSqlite.DatabaseSync) => A) => {
  const db = new NodeSqlite.DatabaseSync(database, { readOnly: true, timeout: 5000 });
  try {
    return read(db);
  } finally {
    db.close();
  }
};

/** Whether a database holds no live project or thread of its own, apart from the dev bootstrap project. */
const isEmptyDatabase = Effect.fn("Armada.carryOver.isEmptyDatabase")(function* (
  database: string,
  bootstrapRoot: string | undefined,
) {
  if (!(yield* (yield* FileSystem.FileSystem).exists(database))) return true;
  // A database that cannot be read is not offered for replacement.
  return yield* Effect.try({
    try: () =>
      query(database, (db) => {
        if (Number(db.prepare(TABLES).get()?.n) === 0) return true;
        return Number(db.prepare(OWNED).get(bootstrapRoot ?? null)?.n) === 0;
      }),
    catch: failure("Could not read Armada's database."),
  }).pipe(Effect.orElseSucceed(() => false));
});

const sourceOf = Effect.fn("Armada.carryOver.source")(function* (homes: Homes) {
  const path = yield* Path.Path;
  const source = path.join(homes.home, ".t3");
  if (path.resolve(source) === path.resolve(homes.armadaHome)) return undefined;
  const exists = yield* (yield* FileSystem.FileSystem).exists(path.join(source, DATABASE));
  return exists ? source : undefined;
});

/** The T3 home to offer, while one has a database and Armada has no data of its own. */
export const offer = Effect.fn("Armada.carryOver.offer")(
  function* (homes: Homes) {
    const source = yield* sourceOf(homes);
    if (source === undefined) return null;
    const path = yield* Path.Path;
    const empty = yield* isEmptyDatabase(
      path.join(homes.armadaHome, DATABASE),
      homes.bootstrapRoot,
    );
    return empty ? source : null;
  },
  Effect.orElseSucceed(() => null),
);

const vacuumInto = (database: string | URL, target: string) =>
  Effect.try({
    try: () => query(database, (db) => db.prepare("VACUUM INTO ?").run(target)),
    catch: failure("Could not read the T3 Code database."),
  });

const snapshot = Effect.fn("Armada.carryOver.snapshot")(function* (
  database: string,
  target: string,
) {
  const fs = yield* FileSystem.FileSystem;
  const stopped = Effect.map(
    Effect.all([fs.exists(`${database}-wal`), fs.exists(`${database}-shm`)]),
    ([wal, shm]) => !wal && !shm,
  );
  const identity = Effect.map(fs.stat(database), (info) =>
    [
      Option.getOrUndefined(info.mtime)?.getTime(),
      info.size,
      Option.getOrUndefined(info.ino),
    ].join(),
  );
  // A read-only handle creates the -wal and -shm files of a stopped app's database, so read
  // that one as immutable, and fall back if the app started writing in the meantime.
  if (yield* stopped) {
    const before = yield* identity;
    const url = NodeURL.pathToFileURL(database);
    url.searchParams.set("immutable", "1");
    yield* vacuumInto(url, target);
    if ((yield* stopped) && before === (yield* identity)) return;
    yield* fs.remove(target);
  }
  yield* vacuumInto(database, target);
});

const holdHome = (lock: string) =>
  Effect.acquireRelease(
    Effect.try({
      try: () => {
        const db = new NodeSqlite.DatabaseSync(lock, { timeout: 0 });
        try {
          db.exec("BEGIN EXCLUSIVE");
          return db;
        } catch (cause) {
          db.close();
          throw cause;
        }
      },
      catch: (cause) =>
        cause instanceof Error && "errcode" in cause && cause.errcode === 5
          ? new HomeBusy()
          : new CarryOverError({ message: "Could not lock Armada's data folder." }),
    }).pipe(
      // A replaced bridge's server needs several seconds to notice and release the home.
      Effect.retry({
        schedule: Schedule.spaced("500 millis"),
        times: 60,
        while: (error) => error._tag === "HomeBusy",
      }),
      Effect.catchTags({
        HomeBusy: () =>
          Effect.fail(
            new CarryOverError({ message: "Another Armada server is still using its data." }),
          ),
      }),
    ),
    (db) => Effect.sync(() => db.close()),
  );

const Settings = Schema.Record(Schema.String, Schema.Unknown);
const decodeSettings = Schema.decodeOption(fromLenientJson(Settings));
const encodeSettings = Schema.encodeEffect(fromJsonStringPretty(Settings));

/**
 * Copies the T3 app's history, projects, settings and keybindings into Armada's home. The T3
 * home is only read; Armada's replaced files move to a backup folder next to its data.
 */
export const bringOver = Effect.fn("Armada.carryOver.bringOver")(
  function* (homes: Homes) {
    const fs = yield* FileSystem.FileSystem;
    const path = yield* Path.Path;
    const stateDir = path.join(homes.armadaHome, "userdata");
    yield* fs.makeDirectory(stateDir, { recursive: true, mode: 0o700 });
    yield* holdHome(path.join(stateDir, "server-owner.sqlite"));
    const source = yield* sourceOf(homes);
    if (source === undefined) {
      return yield* new CarryOverError({ message: "There is no T3 Code data to bring over." });
    }
    if (!(yield* isEmptyDatabase(path.join(homes.armadaHome, DATABASE), homes.bootstrapRoot))) {
      return yield* new CarryOverError({
        message: "Armada already has projects or threads of its own.",
      });
    }

    const stage = path.join(homes.armadaHome, ".carry-over");
    const from = (relative: string) => path.join(source, relative);
    const staged = (relative: string) => path.join(stage, relative);
    const placed = [DATABASE];
    yield* fs.remove(stage, { recursive: true, force: true });
    yield* Effect.addFinalizer(() =>
      fs.remove(stage, { recursive: true, force: true }).pipe(Effect.ignore),
    );
    yield* fs.makeDirectory(staged("userdata/secrets"), { recursive: true, mode: 0o700 });

    yield* snapshot(from(DATABASE), staged(DATABASE));
    const counts = yield* Effect.try({
      try: () =>
        query(staged(DATABASE), (db) => {
          if (db.prepare("PRAGMA quick_check").get()?.quick_check !== "ok") throw new Error();
          const row = db.prepare(COUNTS).get();
          return {
            projects: Number(row?.projects),
            threads: Number(row?.threads),
            migrations: migrations(db) ?? new Set<string>(),
          };
        }),
      catch: failure("The copied T3 Code database did not pass its check."),
    });
    const own = path.join(homes.armadaHome, DATABASE);
    const known = (yield* fs.exists(own))
      ? yield* Effect.try({
          try: () => query(own, migrations),
          catch: failure("Could not read Armada's database."),
        })
      : undefined;
    if (known && [...counts.migrations].some((id) => !known.has(id))) {
      return yield* new CarryOverError({
        message: "T3 Code's database comes from a T3 Code version Armada's server cannot open.",
      });
    }

    const settings = yield* fs
      .readFileString(from("userdata/settings.json"))
      .pipe(Effect.option, Effect.map(Option.flatMap(decodeSettings)));
    if (Option.isSome(settings)) {
      // Armada keeps its own worktrees folder, so its cleanup never touches worktrees the T3 app still uses.
      const kept = Object.entries(settings.value).filter(([key]) => !WORKTREE_SETTINGS.has(key));
      const text = yield* encodeSettings(Object.fromEntries(kept)).pipe(
        Effect.mapError(failure("Could not copy the T3 Code settings.")),
      );
      yield* fs.writeFileString(staged("userdata/settings.json"), text + "\n");
      placed.push("userdata/settings.json");
    }
    for (const relative of COPIED) {
      if (!(yield* fs.exists(from(relative)))) continue;
      yield* fs.copy(from(relative), staged(relative), { preserveTimestamps: true });
      placed.push(relative);
    }
    const secrets = yield* fs
      .readDirectory(from("userdata/secrets"))
      .pipe(Effect.orElseSucceed((): ReadonlyArray<string> => []));
    for (const name of secrets.filter((name) => !isInstallSecret(name))) {
      const relative = `userdata/secrets/${name}`;
      yield* fs.copyFile(from(relative), staged(relative));
      yield* fs.chmod(staged(relative), 0o600);
      placed.push(relative);
    }

    const backup = path.join(
      homes.armadaHome,
      `carry-over-backup-${yield* Clock.currentTimeMillis}`,
    );
    const moves: Array<readonly [string, string]> = [];
    const move = (from: string, to: string) =>
      fs.makeDirectory(path.dirname(to), { recursive: true }).pipe(
        Effect.andThen(fs.rename(from, to)),
        Effect.tap(() => Effect.sync(() => moves.push([from, to]))),
      );
    const undo = Effect.suspend(() =>
      Effect.forEach(moves.toReversed(), ([from, to]) => fs.rename(to, from), { discard: true }),
    );
    const aside = [...placed, ...["-wal", "-shm", "-journal"].map((end) => DATABASE + end)];
    yield* Effect.gen(function* () {
      for (const relative of aside) {
        const current = path.join(homes.armadaHome, relative);
        if (yield* fs.exists(current)) yield* move(current, path.join(backup, relative));
      }
      for (const relative of placed) {
        yield* move(staged(relative), path.join(homes.armadaHome, relative));
      }
    }).pipe(
      Effect.catch(() =>
        undo.pipe(
          Effect.andThen(fs.remove(backup, { recursive: true, force: true }).pipe(Effect.ignore)),
          Effect.match({
            onSuccess: () => "Could not put the copied data in place. Armada kept its own data.",
            onFailure: () =>
              `Could not put the copied data in place. Armada's own data is in ${backup}.`,
          }),
          Effect.flatMap((message) => Effect.fail(new CarryOverError({ message }))),
        ),
      ),
    );
    return { projects: counts.projects, threads: counts.threads };
  },
  Effect.scoped,
  Effect.catchTags({
    PlatformError: (error) =>
      Effect.fail(new CarryOverError({ message: `Could not copy T3 Code data. ${error.message}` })),
  }),
);

/** Brings data over when asked, then reports what the welcome screen may offer. */
export const prepare = Effect.fn("Armada.carryOver.prepare")(function* (
  homes: Homes,
  run: boolean,
) {
  const outcome = run
    ? yield* bringOver(homes).pipe(
        Effect.match({
          onSuccess: (result) => ({ result, error: null }),
          onFailure: (error) => ({ result: null, error: error.message }),
        }),
      )
    : { result: null, error: null };
  return {
    type: "carryOver",
    source: yield* offer(homes),
    bootstrapRoot: homes.bootstrapRoot ?? null,
    ...outcome,
  };
});
