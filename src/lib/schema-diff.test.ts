/// <reference types="node" />
// Run: node --experimental-strip-types src/lib/schema-diff.test.ts
import assert from "node:assert/strict";
import { diffSchemas, type SchemaSnapshot } from "./schema-diff.ts";
import type { ColumnDetail } from "./types.ts";

const col = (name: string, type_name: string, extra: Partial<ColumnDetail> = {}): ColumnDetail => ({
  name,
  type_name,
  nullable: true,
  default_value: null,
  is_primary_key: false,
  max_length: null,
  ordinal_position: 0,
  ...extra,
});

const source: SchemaSnapshot = {
  schema: "app",
  tables: [
    {
      name: "users",
      columns: [
        col("id", "integer", {
          nullable: false,
          default_value: "nextval('app.users_id_seq'::regclass)",
          is_primary_key: true,
        }),
        col("email", "character varying", { nullable: false, max_length: 255 }),
        col("age", "bigint"),
      ],
      indexes: [
        {
          name: "users_pkey",
          columns: "id",
          is_unique: true,
          is_primary: true,
          index_type: "btree",
          definition: "CREATE UNIQUE INDEX users_pkey ON app.users USING btree (id)",
        },
        {
          name: "users_email_idx",
          columns: "email",
          is_unique: false,
          is_primary: false,
          index_type: "btree",
          definition: "CREATE INDEX users_email_idx ON app.users USING btree (lower(email))",
        },
      ],
      constraints: [
        {
          name: "users_pkey",
          constraint_type: "PRIMARY KEY",
          columns: "id",
          foreign_table: null,
          foreign_columns: null,
          definition: "PRIMARY KEY (id)",
        },
      ],
    },
    {
      name: "posts",
      columns: [
        col("id", "bigint", { nullable: false, default_value: "nextval('app.posts_id_seq'::regclass)" }),
        col("user_id", "integer"),
        col("status", "text", { default_value: "'draft'::text" }),
      ],
      indexes: [],
      constraints: [
        {
          name: "posts_user_fk",
          constraint_type: "FOREIGN KEY",
          columns: "user_id",
          foreign_table: "app.users",
          foreign_columns: "id",
          definition: "FOREIGN KEY (user_id) REFERENCES app.users(id)",
        },
      ],
    },
  ],
};

const target: SchemaSnapshot = {
  schema: "staging",
  tables: [
    {
      name: "users",
      columns: [
        col("id", "integer", {
          nullable: false,
          default_value: "nextval('staging.users_id_seq'::regclass)",
          is_primary_key: true,
        }),
        col("email", "character varying", { nullable: true, max_length: 100 }),
        col("legacy", "text"),
      ],
      indexes: [
        {
          name: "users_pkey",
          columns: "id",
          is_unique: true,
          is_primary: true,
          index_type: "btree",
          definition: "CREATE UNIQUE INDEX users_pkey ON staging.users USING btree (id)",
        },
        {
          name: "users_email_idx",
          columns: "email",
          is_unique: false,
          is_primary: false,
          index_type: "btree",
          definition: "CREATE INDEX users_email_idx ON staging.users USING btree (lower(email))",
        },
      ],
      constraints: [
        {
          name: "users_pkey",
          constraint_type: "PRIMARY KEY",
          columns: "id",
          foreign_table: null,
          foreign_columns: null,
          definition: "PRIMARY KEY (id)",
        },
      ],
    },
    { name: "old_stuff", columns: [col("id", "integer")], indexes: [], constraints: [] },
    { name: "old_links", columns: [col("id", "integer")], indexes: [], constraints: [] },
  ],
};

const { tables, sql } = diffSchemas(source, target);

assert.deepEqual(
  tables.map((t) => [t.table, t.kind]),
  [
    ["old_links", "removed"],
    ["old_stuff", "removed"],
    ["posts", "added"],
    ["users", "changed"],
  ],
);

const users = tables.find((t) => t.table === "users")!;
assert.deepEqual(
  users.changes.map((c) => [c.object, c.name, c.kind]).sort(),
  [
    ["column", "age", "added"],
    ["column", "email", "changed"],
    ["column", "legacy", "removed"],
  ],
  "schema-qualified index defs and serial defaults in different schemas must not show as changes",
);

const expect = [
  `DROP TABLE "staging"."old_stuff", "staging"."old_links";`,
  `CREATE TABLE "staging"."posts" (\n  "id" bigserial NOT NULL,\n  "user_id" integer,\n  "status" text DEFAULT 'draft'::text\n);`,
  `ALTER TABLE "staging"."users" ADD COLUMN "age" bigint;`,
  `ALTER TABLE "staging"."users" ALTER COLUMN "email" TYPE character varying(255) USING "email"::character varying(255);`,
  `ALTER TABLE "staging"."users" ALTER COLUMN "email" SET NOT NULL;`,
  `ALTER TABLE "staging"."users" DROP COLUMN "legacy";`,
  `ALTER TABLE "staging"."posts" ADD CONSTRAINT "posts_user_fk" FOREIGN KEY (user_id) REFERENCES "staging".users(id);`,
];
for (const stmt of expect) assert.ok(sql.includes(stmt), `missing:\n${stmt}\n--- in ---\n${sql}`);
assert.ok(sql.indexOf("DROP TABLE") < sql.indexOf("CREATE TABLE"));
assert.ok(sql.indexOf("CREATE TABLE") < sql.indexOf("ADD CONSTRAINT"));

const changedIdx = diffSchemas(source, {
  ...source,
  tables: source.tables.map((t) =>
    t.name !== "users"
      ? t
      : {
          ...t,
          indexes: t.indexes.map((i) =>
            i.is_primary ? i : { ...i, definition: i.definition.replace("lower(email)", "email") },
          ),
        },
  ),
});
assert.equal(changedIdx.tables.length, 1);
assert.equal(changedIdx.tables[0].changes[0].object, "index");
assert.equal(
  changedIdx.sql,
  `DROP INDEX "app"."users_email_idx";\n\nCREATE INDEX users_email_idx ON "app".users USING btree (lower(email));`,
);

assert.deepEqual(diffSchemas(source, source), { tables: [], sql: "" });

console.log("schema-diff: all checks passed");
