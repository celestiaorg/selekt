import { useState, useEffect } from "react";
import {
  Function as FnIcon,
  Lightning,
  Hash,
  ListBullets,
  PuzzlePiece,
  CircleNotch,
  Copy,
  ArrowsClockwise,
  UserCircle,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import { executeQuery, getRoles } from "@/lib/commands";
import { highlightSql } from "@/lib/sql-highlight";
import { toast } from "sonner";
import type { ObjectKind, QueryResult } from "@/lib/types";

interface ObjectDetailProps {
  kind: ObjectKind;
  schema: string;
  name: string;
  meta?: Record<string, unknown>;
}

function DetailRow({ label, value, mono }: { label: string; value: string | null | undefined; mono?: boolean }) {
  if (value === null || value === undefined) return null;
  return (
    <div className="flex items-baseline gap-4 py-2 px-5 border-b border-line-soft">
      <span className="w-36 shrink-0 text-tiny tracking-wider uppercase text-text-3 font-semibold">{label}</span>
      <span className={`text-body text-text break-all ${mono ? "font-mono" : ""}`}>{value}</span>
    </div>
  );
}

function CodeBlock({ code, copyLabel }: { code: string; copyLabel?: string }) {
  function handleCopy() {
    navigator.clipboard.writeText(code);
    toast.success(copyLabel ? `${copyLabel} copied` : "Copied");
  }

  return (
    <div className="relative group">
      <button
        onClick={handleCopy}
        className="absolute top-2 right-2 opacity-0 group-hover:opacity-100 flex items-center gap-1.5 h-6 px-2.5 rounded bg-panel border border-line-soft text-text-3 hover:text-accent text-tiny tracking-wider uppercase transition-all"
      >
        <Copy size={10} /> Copy
      </button>
      <pre className="p-4 overflow-auto font-mono text-body leading-relaxed text-text">{highlightSql(code)}</pre>
    </div>
  );
}

function FunctionDetail({ schema, name }: { schema: string; name: string }) {
  const connId = useStore((s) => s.activeConnectionId);
  const [loading, setLoading] = useState(true);
  const [source, setSource] = useState<string | null>(null);
  const [meta, setMeta] = useState<{ lang: string; returnType: string; args: string; kind: string } | null>(null);

  async function load() {
    if (!connId) return;
    setLoading(true);
    try {
      const metaResult = await executeQuery(
        connId,
        `SELECT p.prokind, pg_get_function_arguments(p.oid) AS args,
                pg_get_function_result(p.oid) AS return_type, l.lanname AS language
         FROM pg_proc p
         JOIN pg_namespace n ON n.oid = p.pronamespace
         JOIN pg_language l ON l.oid = p.prolang
         WHERE n.nspname = '${schema}' AND p.proname = '${name}'
         LIMIT 1`,
      );
      if (metaResult.rows.length > 0) {
        const r = metaResult.rows[0];
        const kindMap: Record<string, string> = { f: "function", p: "procedure", a: "aggregate", w: "window" };
        setMeta({
          kind: kindMap[r[0] ?? "f"] ?? "function",
          args: r[1] ?? "",
          returnType: r[2] ?? "void",
          lang: r[3] ?? "sql",
        });
      }

      const srcResult = await executeQuery(
        connId,
        `SELECT pg_get_functiondef(p.oid)
         FROM pg_proc p
         JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = '${schema}' AND p.proname = '${name}'
         LIMIT 1`,
      );
      if (srcResult.rows.length > 0 && srcResult.rows[0][0]) {
        setSource(srcResult.rows[0][0]);
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    load();
  }, [connId, schema, name]); // eslint-disable-line react-hooks/exhaustive-deps

  if (loading) return <Loading />;

  return (
    <div className="h-full flex flex-col overflow-auto">
      <div className="border-b border-line-soft">
        <DetailRow label="Name" value={name} mono />
        <DetailRow label="Schema" value={schema} />
        <DetailRow label="Type" value={meta?.kind} />
        <DetailRow label="Arguments" value={meta?.args || "(none)"} mono />
        <DetailRow label="Returns" value={meta?.returnType} mono />
        <DetailRow label="Language" value={meta?.lang} />
      </div>
      {source && (
        <div className="flex-1 min-h-0 bg-inset border-t border-line-soft">
          <div className="px-5 py-2 border-b border-line-soft">
            <span className="text-tiny tracking-wider uppercase text-text-3 font-semibold">Definition</span>
          </div>
          <CodeBlock code={source} copyLabel="Function definition" />
        </div>
      )}
    </div>
  );
}

function TriggerDetail({ schema, name }: { schema: string; name: string }) {
  const connId = useStore((s) => s.activeConnectionId);
  const isSqlite = useStore((s) => s.activeConnection?.db_type === "sqlite");
  const [loading, setLoading] = useState(true);
  const [definition, setDefinition] = useState<string | null>(null);
  const [info, setInfo] = useState<{ table: string; timing: string; event: string; forEach: string } | null>(null);

  async function load() {
    if (!connId) return;
    setLoading(true);
    try {
      if (isSqlite) {
        const res = await executeQuery(
          connId,
          `SELECT sql FROM sqlite_master WHERE type = 'trigger' AND name = '${name}'`,
        );
        if (res.rows.length > 0) setDefinition(res.rows[0][0]);
      } else {
        const res = await executeQuery(
          connId,
          `SELECT
            pg_get_triggerdef(t.oid, true) AS definition,
            c.relname AS table_name,
            CASE t.tgtype & 66
              WHEN 2 THEN 'BEFORE'
              WHEN 64 THEN 'INSTEAD OF'
              ELSE 'AFTER'
            END AS timing,
            CASE
              WHEN (t.tgtype & 4) != 0 THEN 'INSERT'
              WHEN (t.tgtype & 8) != 0 THEN 'DELETE'
              WHEN (t.tgtype & 16) != 0 THEN 'UPDATE'
              WHEN (t.tgtype & 32) != 0 THEN 'TRUNCATE'
              ELSE 'UNKNOWN'
            END AS event,
            CASE WHEN (t.tgtype & 1) != 0 THEN 'ROW' ELSE 'STATEMENT' END AS for_each
           FROM pg_trigger t
           JOIN pg_class c ON c.oid = t.tgrelid
           JOIN pg_namespace n ON n.oid = c.relnamespace
           WHERE n.nspname = '${schema}' AND t.tgname = '${name}'
           LIMIT 1`,
        );
        if (res.rows.length > 0) {
          const r = res.rows[0];
          setDefinition(r[0]);
          setInfo({ table: r[1] ?? "", timing: r[2] ?? "", event: r[3] ?? "", forEach: r[4] ?? "" });
        }
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    load();
  }, [connId, schema, name]); // eslint-disable-line react-hooks/exhaustive-deps

  if (loading) return <Loading />;

  return (
    <div className="h-full flex flex-col overflow-auto">
      <div className="border-b border-line-soft">
        <DetailRow label="Name" value={name} mono />
        <DetailRow label="Schema" value={schema} />
        {info && (
          <>
            <DetailRow label="Table" value={info.table} mono />
            <DetailRow label="Timing" value={info.timing} />
            <DetailRow label="Event" value={info.event} />
            <DetailRow label="For Each" value={info.forEach} />
          </>
        )}
      </div>
      {definition && (
        <div className="flex-1 min-h-0 bg-inset border-t border-line-soft">
          <div className="px-5 py-2 border-b border-line-soft">
            <span className="text-tiny tracking-wider uppercase text-text-3 font-semibold">Definition</span>
          </div>
          <CodeBlock code={definition} copyLabel="Trigger definition" />
        </div>
      )}
    </div>
  );
}

function SequenceDetail({ schema, name }: { schema: string; name: string }) {
  const connId = useStore((s) => s.activeConnectionId);
  const [loading, setLoading] = useState(true);
  const [info, setInfo] = useState<Record<string, string | null>>({});

  async function load() {
    if (!connId) return;
    setLoading(true);
    try {
      const res = await executeQuery(
        connId,
        `SELECT
           sequencename, data_type::text, start_value::text, last_value::text,
           increment_by::text, min_value::text, max_value::text, cache_size::text,
           CASE WHEN cycle THEN 'YES' ELSE 'NO' END AS cycle
         FROM pg_sequences
         WHERE schemaname = '${schema}' AND sequencename = '${name}'`,
      );
      if (res.rows.length > 0) {
        const r = res.rows[0];
        setInfo({
          name: r[0],
          dataType: r[1],
          startValue: r[2],
          lastValue: r[3],
          increment: r[4],
          minValue: r[5],
          maxValue: r[6],
          cacheSize: r[7],
          cycle: r[8],
        });
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    load();
  }, [connId, schema, name]); // eslint-disable-line react-hooks/exhaustive-deps

  if (loading) return <Loading />;

  return (
    <div className="h-full overflow-auto">
      <DetailRow label="Name" value={info.name} mono />
      <DetailRow label="Schema" value={schema} />
      <DetailRow label="Data Type" value={info.dataType} mono />
      <DetailRow label="Current Value" value={info.lastValue ?? "not yet accessed"} mono />
      <DetailRow label="Start Value" value={info.startValue} mono />
      <DetailRow label="Increment" value={info.increment} mono />
      <DetailRow label="Min Value" value={info.minValue} mono />
      <DetailRow label="Max Value" value={info.maxValue} mono />
      <DetailRow label="Cache Size" value={info.cacheSize} mono />
      <DetailRow label="Cycle" value={info.cycle} />
    </div>
  );
}

function EnumDetail({ schema, name }: { schema: string; name: string }) {
  const connId = useStore((s) => s.activeConnectionId);
  const [loading, setLoading] = useState(true);
  const [values, setValues] = useState<string[]>([]);

  async function load() {
    if (!connId) return;
    setLoading(true);
    try {
      const res = await executeQuery(
        connId,
        `SELECT enumlabel
         FROM pg_enum
         JOIN pg_type ON pg_type.oid = enumtypid
         JOIN pg_namespace n ON n.oid = typnamespace
         WHERE typname = '${name}' AND n.nspname = '${schema}'
         ORDER BY enumsortorder`,
      );
      setValues(res.rows.map((r) => r[0] ?? ""));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    load();
  }, [connId, schema, name]); // eslint-disable-line react-hooks/exhaustive-deps

  if (loading) return <Loading />;

  return (
    <div className="h-full overflow-auto">
      <DetailRow label="Name" value={name} mono />
      <DetailRow label="Schema" value={schema} />
      <DetailRow label="Value Count" value={String(values.length)} />
      <div className="px-5 py-3 border-b border-line-soft">
        <span className="text-tiny tracking-wider uppercase text-text-3 font-semibold block mb-2">Values</span>
        <div className="flex flex-wrap gap-1.5">
          {values.map((v, i) => (
            <span
              key={i}
              className="inline-flex items-center gap-1.5 h-6 px-2.5 rounded bg-panel-2 border border-line-soft font-mono text-small text-text"
            >
              <span className="text-tiny text-text-4 tabular">{i + 1}</span>
              {v}
            </span>
          ))}
        </div>
      </div>
      <div className="px-5 py-3">
        <span className="text-tiny tracking-wider uppercase text-text-3 font-semibold block mb-2">Usage</span>
        <code className="block font-mono text-small text-text-2 bg-inset border border-line-soft rounded p-3">
          ALTER TYPE {schema}.{name} ADD VALUE 'new_value';
        </code>
      </div>
    </div>
  );
}

function ExtensionDetail({ name }: { name: string; schema: string }) {
  const connId = useStore((s) => s.activeConnectionId);
  const [loading, setLoading] = useState(true);
  const [info, setInfo] = useState<Record<string, string | null>>({});
  const [objects, setObjects] = useState<QueryResult | null>(null);

  async function load() {
    if (!connId) return;
    setLoading(true);
    try {
      const res = await executeQuery(
        connId,
        `SELECT e.extname, e.extversion, n.nspname AS schema,
                COALESCE(d.description, '') AS description,
                e.extrelocatable::text AS relocatable
         FROM pg_extension e
         JOIN pg_namespace n ON n.oid = e.extnamespace
         LEFT JOIN pg_description d ON d.objoid = e.oid AND d.classoid = 'pg_extension'::regclass
         WHERE e.extname = '${name}'`,
      );
      if (res.rows.length > 0) {
        const r = res.rows[0];
        setInfo({
          name: r[0],
          version: r[1],
          schema: r[2],
          description: r[3],
          relocatable: r[4],
        });
      }

      const objRes = await executeQuery(
        connId,
        `SELECT classid::regclass::text AS type, objid::regclass::text AS name
         FROM pg_depend
         WHERE refclassid = 'pg_extension'::regclass
           AND refobjid = (SELECT oid FROM pg_extension WHERE extname = '${name}')
           AND deptype = 'e'
         ORDER BY classid::regclass::text, objid::regclass::text
         LIMIT 50`,
      );
      if (objRes.row_count > 0) setObjects(objRes);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    load();
  }, [connId, name]); // eslint-disable-line react-hooks/exhaustive-deps

  if (loading) return <Loading />;

  return (
    <div className="h-full overflow-auto">
      <DetailRow label="Name" value={info.name} mono />
      <DetailRow label="Version" value={info.version} />
      <DetailRow label="Schema" value={info.schema} mono />
      <DetailRow label="Description" value={info.description} />
      <DetailRow label="Relocatable" value={info.relocatable === "true" ? "Yes" : "No"} />
      {objects && objects.row_count > 0 && (
        <div className="px-5 py-3 border-t border-line-soft">
          <span className="text-tiny tracking-wider uppercase text-text-3 font-semibold block mb-2">
            Provided Objects ({objects.row_count})
          </span>
          <div className="bg-inset border border-line-soft rounded overflow-hidden">
            <table className="w-full text-small">
              <thead>
                <tr className="border-b border-line-soft bg-panel">
                  <th className="text-left px-3 py-1.5 text-tiny tracking-wider uppercase text-text-3 font-semibold">
                    Type
                  </th>
                  <th className="text-left px-3 py-1.5 text-tiny tracking-wider uppercase text-text-3 font-semibold">
                    Name
                  </th>
                </tr>
              </thead>
              <tbody>
                {objects.rows.map((r, i) => (
                  <tr key={i} className="border-b border-line-soft last:border-b-0 hover:bg-hover">
                    <td className="px-3 py-1.5 text-text-3">{r[0]}</td>
                    <td className="px-3 py-1.5 font-mono text-text">{r[1]}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}
    </div>
  );
}

function RoleDetail({ name }: { name: string; schema: string }) {
  const connId = useStore((s) => s.activeConnectionId);
  const [loading, setLoading] = useState(true);
  const [role, setRole] = useState<import("@/lib/types").RoleInfo | null>(null);
  const [grants, setGrants] = useState<{ table: string; privileges: string }[]>([]);

  async function load() {
    if (!connId) return;
    setLoading(true);
    try {
      const roles = await getRoles(connId);
      const found = roles.find((r) => r.name === name);
      if (found) setRole(found);

      const res = await executeQuery(
        connId,
        `SELECT table_schema || '.' || table_name AS table_name,
                string_agg(privilege_type, ', ' ORDER BY privilege_type) AS privileges
         FROM information_schema.table_privileges
         WHERE grantee = '${name}'
         GROUP BY table_schema, table_name
         ORDER BY table_schema, table_name
         LIMIT 100`,
      );
      setGrants(res.rows.map((r) => ({ table: r[0] ?? "", privileges: r[1] ?? "" })));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    load();
  }, [connId, name]); // eslint-disable-line react-hooks/exhaustive-deps

  if (loading) return <Loading />;
  if (!role) return <div className="p-4 text-text-3 text-body">Role not found</div>;

  return (
    <div className="h-full overflow-auto">
      <DetailRow label="Name" value={role.name} mono />
      <DetailRow label="Can Login" value={role.can_login ? "Yes" : "No"} />
      <DetailRow label="Superuser" value={role.is_superuser ? "Yes" : "No"} />
      <DetailRow label="Create DB" value={role.can_create_db ? "Yes" : "No"} />
      <DetailRow label="Create Role" value={role.can_create_role ? "Yes" : "No"} />
      <DetailRow label="Replication" value={role.is_replication ? "Yes" : "No"} />
      <DetailRow
        label="Conn. Limit"
        value={role.connection_limit === -1 ? "Unlimited" : String(role.connection_limit)}
      />
      <DetailRow label="Valid Until" value={role.valid_until ?? "No expiry"} />
      <DetailRow label="Config" value={role.config ?? "(none)"} />

      {role.member_of.length > 0 && (
        <div className="px-5 py-3 border-b border-line-soft">
          <span className="text-tiny tracking-wider uppercase text-text-3 font-semibold block mb-2">Member Of</span>
          <div className="flex flex-wrap gap-1.5">
            {role.member_of.map((r) => (
              <span
                key={r}
                className="inline-flex items-center h-6 px-2.5 rounded bg-panel-2 border border-line-soft font-mono text-small text-text"
              >
                {r}
              </span>
            ))}
          </div>
        </div>
      )}

      {grants.length > 0 && (
        <div className="px-5 py-3 border-b border-line-soft">
          <span className="text-tiny tracking-wider uppercase text-text-3 font-semibold block mb-2">
            Table Privileges ({grants.length})
          </span>
          <div className="bg-inset border border-line-soft rounded overflow-hidden">
            <table className="w-full text-small">
              <thead>
                <tr className="border-b border-line-soft bg-panel">
                  <th className="text-left px-3 py-1.5 text-tiny tracking-wider uppercase text-text-3 font-semibold">
                    Table
                  </th>
                  <th className="text-left px-3 py-1.5 text-tiny tracking-wider uppercase text-text-3 font-semibold">
                    Privileges
                  </th>
                </tr>
              </thead>
              <tbody>
                {grants.map((g) => (
                  <tr key={g.table} className="border-b border-line-soft last:border-b-0 hover:bg-hover">
                    <td className="px-3 py-1.5 font-mono text-text">{g.table}</td>
                    <td className="px-3 py-1.5 text-text-2">{g.privileges}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}
    </div>
  );
}

function Loading() {
  return (
    <div className="h-full flex items-center justify-center">
      <CircleNotch size={16} className="animate-spin text-accent" />
    </div>
  );
}

const ICON_MAP: Record<ObjectKind, { icon: typeof FnIcon; color: string; label: string }> = {
  function: { icon: FnIcon, color: "text-ok", label: "Function" },
  trigger: { icon: Lightning, color: "text-warning", label: "Trigger" },
  sequence: { icon: Hash, color: "text-type-number", label: "Sequence" },
  enum: { icon: ListBullets, color: "text-type-string", label: "Enum" },
  extension: { icon: PuzzlePiece, color: "text-accent", label: "Extension" },
  role: { icon: UserCircle, color: "text-info", label: "Role" },
};

export function ObjectDetail({ kind, schema, name, meta }: ObjectDetailProps) {
  const connId = useStore((s) => s.activeConnectionId);
  const { icon: Icon, color, label } = ICON_MAP[kind];

  return (
    <div className="h-full flex flex-col bg-panel overflow-hidden">
      {/* Header */}
      <div className="shrink-0 flex items-center gap-3 px-5 h-10 border-b border-line-soft">
        <Icon size={14} weight="duotone" className={color} />
        <span className="font-semibold text-body-lg text-text">{name}</span>
        <span className="text-tiny tracking-wider uppercase text-text-4 px-2 py-0.5 rounded bg-panel-2 border border-line-soft">
          {label}
        </span>
        <span className="text-small text-text-3 font-mono">{schema}</span>
      </div>

      {/* Body */}
      <div className="flex-1 min-h-0 overflow-auto">
        {kind === "function" && <FunctionDetail schema={schema} name={name} />}
        {kind === "trigger" && <TriggerDetail schema={schema} name={name} />}
        {kind === "sequence" && <SequenceDetail schema={schema} name={name} />}
        {kind === "enum" && <EnumDetail schema={schema} name={name} />}
        {kind === "extension" && <ExtensionDetail schema={schema} name={name} />}
        {kind === "role" && <RoleDetail schema={schema} name={name} />}
      </div>
    </div>
  );
}
