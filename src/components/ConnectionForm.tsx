import { useState, useRef, useEffect, useCallback } from "react";
import {
  ArrowLeft,
  CircleNotch,
  CheckCircle,
  XCircle,
  PlugsConnected,
  FloppyDisk,
  Lightning,
  Eye,
  EyeSlash,
  FolderOpen,
  ShieldCheck,
  Sparkle,
} from "@phosphor-icons/react";
import { testConnection, aiTroubleshootConnection, startSshTunnel, stopSshTunnel } from "@/lib/commands";
import { useStore } from "@/lib/store";
import type { ConnectionConfig, SshConfig } from "@/lib/types";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import { themes, getTheme, DEFAULT_THEME } from "@/lib/themes";
import { aiConfigured } from "@/lib/ai-providers";

interface Props {
  connectError?: { config: ConnectionConfig; error: string } | null;
  initial?: ConnectionConfig;
  onSave: (config: ConnectionConfig) => void;
  onSaveAndConnect: (config: ConnectionConfig) => void;
  onCancel: () => void;
}

function pickInitialColor(saved?: string): string {
  if (saved && themes.some((t) => t.id === saved)) return saved;
  return themes[Math.floor(Math.random() * themes.length)].id;
}

export function ConnectionForm({
  connectError,
  initial,
  onSave,
  onSaveAndConnect,
  onCancel,
}: Props) {
  const [dbType, setDbType] = useState<"postgres" | "sqlite">(initial?.db_type ?? "postgres");
  const [name, setName] = useState(initial?.name ?? "");
  const [host, setHost] = useState(initial?.host ?? "");
  const [port, setPort] = useState(initial?.port?.toString() ?? "");
  const [database, setDatabase] = useState(initial?.database ?? "");
  const [user, setUser] = useState(initial?.user ?? "");
  const [password, setPassword] = useState(initial?.password ?? "");
  const [sslMode, setSslMode] = useState(initial?.ssl_mode ?? "disable");
  const [filePath, setFilePath] = useState(initial?.file_path ?? "");
  const [color, setColor] = useState(() =>
    pickInitialColor(initial?.color)
  );
  const [showPassword, setShowPassword] = useState(false);

  // SSH tunnel state
  const [sshEnabled, setSshEnabled] = useState(initial?.ssh_config?.enabled ?? false);
  const [sshHost, setSshHost] = useState(initial?.ssh_config?.host ?? "");
  const [sshPort, setSshPort] = useState(initial?.ssh_config?.port?.toString() ?? "22");
  const [sshUser, setSshUser] = useState(initial?.ssh_config?.user ?? "");
  const [sshAuthMethod, setSshAuthMethod] = useState(initial?.ssh_config?.auth_method ?? "key");
  const [sshPassword, setSshPassword] = useState(initial?.ssh_config?.password ?? "");
  const [sshKeyPath, setSshKeyPath] = useState(initial?.ssh_config?.key_path ?? "");

  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<string | null>(null);
  const [submitted, setSubmitted] = useState(false);
  const [testError, setTestError] = useState<string | null>(null);
  const [touched, setTouched] = useState<Set<string>>(new Set());
  const [saving, setSaving] = useState(false);
  const [connecting, setConnecting] = useState(false);

  const configIdRef = useRef(initial?.id ?? crypto.randomUUID());
  const hostInputRef = useRef<HTMLInputElement>(null);

  function tryParseConnectionString(raw: string): boolean {
    const s = raw.trim();

    // URI format: postgres[ql]://[user[:password]@]host[:port][/database][?params]
    const uriMatch = s.match(
      /^postgres(?:ql)?:\/\/(?:([^:@]+)(?::([^@]*))?@)?([^/:?]+)(?::([^/?]*))?(?:\/([^?]*))?(?:\?(.*))?$/i
    );
    if (uriMatch) {
      const [, u, pw, h, p, db, qs] = uriMatch;
      if (h) setHost(h);
      if (p && /^\d+$/.test(p)) setPort(p);
      if (db) setDatabase(decodeURIComponent(db));
      if (u) setUser(decodeURIComponent(u));
      if (pw != null) setPassword(decodeURIComponent(pw));
      if (qs) {
        const params = new URLSearchParams(qs);
        const ssl = params.get("sslmode");
        if (ssl) setSslMode(ssl);
      }
      return true;
    }

    // Key-value format: host=localhost port=5432 dbname=mydb user=postgres password=secret
    if (/(?:host|dbname|user)=/.test(s)) {
      const get = (key: string) => {
        const m = s.match(new RegExp(`${key}=(?:'([^']*)'|([^\\s]*))`));
        return m ? (m[1] ?? m[2]) : null;
      };
      const h = get("host");
      const p = get("port");
      const db = get("dbname") ?? get("database");
      const u = get("user");
      const pw = get("password");
      const ssl = get("sslmode");
      if (h) setHost(h);
      if (p) setPort(p);
      if (db) setDatabase(db);
      if (u) setUser(u);
      if (pw != null) setPassword(pw);
      if (ssl) setSslMode(ssl);
      return true;
    }

    return false;
  }

  useEffect(() => {
    function onPaste(e: ClipboardEvent) {
      const text = e.clipboardData?.getData("text") ?? "";
      if (tryParseConnectionString(text)) {
        e.preventDefault();
      }
    }
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const timer = setTimeout(() => hostInputRef.current?.focus(), 100);
    return () => clearTimeout(timer);
  }, []);

  function markTouched(field: string) {
    setTouched((prev) => new Set(prev).add(field));
  }

  const isValid = true;

  const buildConfig = useCallback(
    (): ConnectionConfig => {
      if (dbType === "sqlite") {
        const fileName = filePath.split("/").pop()?.replace(/\.\w+$/, "") ?? "database";
        return {
          id: configIdRef.current,
          name: name.trim() || fileName,
          host: "",
          port: 0,
          database: fileName,
          user: "",
          password: "",
          ssl_mode: "disable",
          color,
          db_type: "sqlite",
          file_path: filePath,
        };
      }
      const h = host.trim() || "localhost";
      const p = parseInt(port) || 5432;
      const db = database.trim() || "postgres";
      const u = user.trim() || "postgres";
      const sshConfig: SshConfig | undefined = sshEnabled ? {
        enabled: true,
        host: sshHost.trim(),
        port: parseInt(sshPort) || 22,
        user: sshUser.trim(),
        auth_method: sshAuthMethod,
        password: sshAuthMethod === "password" ? sshPassword : undefined,
        key_path: sshAuthMethod === "key" ? sshKeyPath : undefined,
      } : undefined;
      return {
        id: configIdRef.current,
        name: name.trim() || `${db}@${h}`,
        host: h,
        port: p,
        database: db,
        user: u,
        password,
        ssl_mode: sslMode,
        color,
        db_type: "postgres",
        ssh_config: sshConfig,
      };
    },
    [name, host, port, database, user, password, sslMode, color, dbType, filePath, sshEnabled, sshHost, sshPort, sshUser, sshAuthMethod, sshPassword, sshKeyPath]
  );

  const testTunnelId = `${configIdRef.current}::test`;

  async function handleTest() {
    if (!isValid) {
      setTouched(new Set(["host", "database", "user"]));
      return;
    }
    setTesting(true);
    setTestResult(null);
    setTestError(null);
    try {
      const config = buildConfig();
      if (config.ssh_config) {
        config.port = await startSshTunnel(testTunnelId, config.id, config.ssh_config, config.host, config.port);
        config.host = "127.0.0.1";
      }
      const result = await testConnection(config);
      setTestResult(result);
    } catch (e) {
      setTestError(String(e));
    } finally {
      stopSshTunnel(testTunnelId).catch(() => {});
      setTesting(false);
    }
  }

  function handleSave() {
    if (!isValid) {
      setTouched(new Set(["host", "database", "user"]));
      return;
    }
    setSaving(true);
    onSave(buildConfig());
  }

  function handleSaveAndConnect() {
    if (!isValid) {
      setTouched(new Set(["host", "database", "user"]));
      return;
    }
    setConnecting(true);
    setSubmitted(true);
    onSaveAndConnect(buildConfig());
  }

  async function handleBrowse() {
    const selected = await open({
      title: "Select SQLite Database",
      filters: [
        { name: "SQLite", extensions: ["db", "sqlite", "sqlite3", "s3db"] },
        { name: "All Files", extensions: ["*"] },
      ],
    });
    if (selected && typeof selected === "string") {
      setFilePath(selected);
      if (!name.trim()) {
        const fileName = selected.split("/").pop()?.replace(/\.\w+$/, "") ?? "";
        setName(fileName);
      }
    }
  }

  function handleKeyDown(e: React.KeyboardEvent) {
    if (e.key === "Enter" && e.metaKey) {
      e.preventDefault();
      handleSaveAndConnect();
    } else if (e.key === "Enter") {
      e.preventDefault();
      handleTest();
    }
  }

  function fieldError(field: string, value: string): string | null {
    if (!touched.has(field)) return null;
    if (!value.trim()) return "Required";
    return null;
  }

  const hostErr = fieldError("host", host);
  const dbErr = fieldError("database", database);
  const userErr = fieldError("user", user);

  return (
    <div className="h-full flex flex-col bg-bg relative" onKeyDown={handleKeyDown}>
      <div className="grain" />
      <div
        className="drag-region h-12 shrink-0"
        onMouseDown={() => getCurrentWindow().startDragging()}
      />

      <div className="flex-1 overflow-auto px-8 py-4">
        <div className="max-w-[560px] mx-auto animate-fade-in">
          <button
            onClick={onCancel}
            type="button"
            className="no-drag group flex items-center gap-2 text-text-3 hover:text-accent mb-6 transition-colors text-small tracking-wider uppercase"
          >
            <ArrowLeft
              size={11}
              weight="bold"
              className="group-hover:-translate-x-0.5 transition-transform"
            />
            Back to connections
          </button>

          <div className="mb-6">
            <div className="label-eyebrow text-accent/80 mb-2">
              {initial ? "EDIT CONNECTION" : "NEW CONNECTION"}
            </div>
            <h2 className="font-display font-bold text-[28px] text-text leading-tight">
              {initial ? (
                <>
                  Update <span className="text-accent">{initial.name}</span>
                </>
              ) : (
                <>
                  Connect to <span className="text-accent">{dbType === "sqlite" ? "SQLite" : "PostgreSQL"}</span>
                </>
              )}
            </h2>
            <p className="text-body text-text-3 mt-1.5">
              Credentials stored locally only.
            </p>
          </div>

          <div className="space-y-4">
            {/* Database Type */}
            <FormField label="Database Type">
              <div className="grid grid-cols-2 gap-1.5">
                {([
                  { value: "postgres" as const, label: "PostgreSQL" },
                  { value: "sqlite" as const, label: "SQLite" },
                ] as const).map((opt) => (
                  <button
                    key={opt.value}
                    type="button"
                    onClick={() => setDbType(opt.value)}
                    className={`h-8 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                      dbType === opt.value
                        ? "bg-accent-soft text-accent border-accent/30"
                        : "bg-inset text-text-3 border-line-soft hover:border-line-strong hover:text-text"
                    }`}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </FormField>

            {/* Color + Name */}
            <div className="flex gap-4 items-end">
              <div className="shrink-0">
                <FieldLabel>Color</FieldLabel>
                <div className="flex gap-1.5 items-center h-8">
                  {themes.map((t) => {
                    const hex = t.colors.accent;
                    return (
                      <button
                        key={t.id}
                        onClick={() => setColor(t.id)}
                        type="button"
                        className="w-4 h-4 rounded-full transition-all hover:scale-125 focus:outline-none"
                        title={t.name}
                        style={{
                          backgroundColor: hex,
                          boxShadow:
                            color === t.id
                              ? `0 0 0 2px var(--color-bg), 0 0 0 3px ${hex}`
                              : "none",
                        }}
                      />
                    );
                  })}
                </div>
              </div>
              <div className="flex-1">
                <FieldLabel>Nickname</FieldLabel>
                <input
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  placeholder={dbType === "sqlite" ? (filePath.split("/").pop() || "my.db") : `${database || "mydb"}@${host || "localhost"}`}
                  className={inputCls(null)}
                />
              </div>
            </div>

            {dbType === "sqlite" ? (
              <>
                {/* SQLite File Path */}
                <FormField label="Database File" required>
                  <div className="flex gap-2">
                    <input
                      value={filePath}
                      onChange={(e) => setFilePath(e.target.value)}
                      placeholder="/path/to/database.db"
                      className={`flex-1 ${inputCls(null)}`}
                    />
                    <button
                      type="button"
                      onClick={handleBrowse}
                      className="shrink-0 flex items-center gap-1.5 h-9 px-3 rounded border border-line-soft bg-panel hover:bg-hover hover:border-line-strong text-text-2 hover:text-text text-tiny tracking-wider uppercase font-semibold transition-all"
                    >
                      <FolderOpen size={13} weight="bold" />
                      Browse
                    </button>
                  </div>
                </FormField>
              </>
            ) : (
              <>
                {/* Host + Port */}
                <div className="grid grid-cols-4 gap-3">
                  <div className="col-span-3">
                    <FormField label="Host" required error={hostErr}>
                      <input
                        ref={hostInputRef}
                        value={host}
                        onChange={(e) => setHost(e.target.value)}
                        onBlur={() => markTouched("host")}
                        placeholder="localhost"
                        className={inputCls(hostErr)}
                      />
                    </FormField>
                  </div>
                  <div>
                    <FormField label="Port">
                      <input
                        value={port}
                        onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))}
                        placeholder="5432"
                        className={inputCls(null)}
                        inputMode="numeric"
                      />
                    </FormField>
                  </div>
                </div>

                {/* Database */}
                <FormField label="Database" required error={dbErr}>
                  <input
                    value={database}
                    onChange={(e) => setDatabase(e.target.value)}
                    onBlur={() => markTouched("database")}
                    placeholder="postgres"
                    className={inputCls(dbErr)}
                  />
                </FormField>

                {/* User + Password */}
                <div className="grid grid-cols-2 gap-3">
                  <FormField label="User" required error={userErr}>
                    <input
                      value={user}
                      onChange={(e) => setUser(e.target.value)}
                      onBlur={() => markTouched("user")}
                      placeholder="postgres"
                      className={inputCls(userErr)}
                    />
                  </FormField>
                  <FormField label="Password">
                    <div className="relative">
                      <input
                        type={showPassword ? "text" : "password"}
                        value={password}
                        onChange={(e) => setPassword(e.target.value)}
                        placeholder="optional"
                        className={`${inputCls(null)} pr-9`}
                      />
                      <button
                        type="button"
                        onClick={() => setShowPassword(!showPassword)}
                        className="absolute right-2 top-1/2 -translate-y-1/2 p-1 text-text-4 hover:text-accent transition-colors"
                        tabIndex={-1}
                      >
                        {showPassword ? <EyeSlash size={13} /> : <Eye size={13} />}
                      </button>
                    </div>
                  </FormField>
                </div>

                {/* SSL */}
                <FormField label="SSL Mode">
                  <div className="grid grid-cols-4 gap-1.5">
                    {[
                      { value: "disable", label: "Off" },
                      { value: "prefer", label: "Prefer" },
                      { value: "require", label: "Require" },
                      { value: "verify-full", label: "Verify" },
                    ].map((opt) => (
                      <button
                        key={opt.value}
                        type="button"
                        onClick={() => setSslMode(opt.value)}
                        className={`h-8 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                          sslMode === opt.value
                            ? "bg-accent-soft text-accent border-accent/30"
                            : "bg-inset text-text-3 border-line-soft hover:border-line-strong hover:text-text"
                        }`}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </FormField>

                {/* SSH Tunnel */}
                <div className="border border-line-soft rounded-md overflow-hidden">
                  <button
                    type="button"
                    onClick={() => setSshEnabled(!sshEnabled)}
                    className={`w-full flex items-center gap-3 px-4 h-10 text-left transition-colors ${
                      sshEnabled ? "bg-accent-soft" : "bg-panel hover:bg-hover"
                    }`}
                  >
                    <ShieldCheck size={14} weight="duotone" className={sshEnabled ? "text-accent" : "text-text-3"} />
                    <span className={`text-small tracking-wider uppercase font-semibold ${sshEnabled ? "text-accent" : "text-text-3"}`}>
                      SSH Tunnel
                    </span>
                    <span className={`ml-auto text-tiny tracking-wider uppercase font-semibold px-2 py-0.5 rounded ${
                      sshEnabled ? "bg-accent/20 text-accent" : "bg-panel-2 text-text-4"
                    }`}>
                      {sshEnabled ? "ON" : "OFF"}
                    </span>
                  </button>
                  {sshEnabled && (
                    <div className="px-4 py-3 space-y-3 border-t border-line-soft">
                      <div className="grid grid-cols-4 gap-3">
                        <div className="col-span-3">
                          <FormField label="SSH Host" required>
                            <input
                              value={sshHost}
                              onChange={(e) => setSshHost(e.target.value)}
                              placeholder="bastion.example.com"
                              className={inputCls(null)}
                            />
                          </FormField>
                        </div>
                        <div>
                          <FormField label="Port">
                            <input
                              value={sshPort}
                              onChange={(e) => setSshPort(e.target.value.replace(/\D/g, ""))}
                              placeholder="22"
                              className={inputCls(null)}
                              inputMode="numeric"
                            />
                          </FormField>
                        </div>
                      </div>
                      <FormField label="SSH User" required>
                        <input
                          value={sshUser}
                          onChange={(e) => setSshUser(e.target.value)}
                          placeholder="ubuntu"
                          className={inputCls(null)}
                        />
                      </FormField>
                      <FormField label="Authentication">
                        <div className="grid grid-cols-2 gap-1.5 mb-2">
                          <button
                            type="button"
                            onClick={() => setSshAuthMethod("key")}
                            className={`h-8 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                              sshAuthMethod === "key"
                                ? "bg-accent-soft text-accent border-accent/30"
                                : "bg-inset text-text-3 border-line-soft hover:border-line-strong"
                            }`}
                          >
                            Private Key
                          </button>
                          <button
                            type="button"
                            onClick={() => setSshAuthMethod("password")}
                            className={`h-8 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                              sshAuthMethod === "password"
                                ? "bg-accent-soft text-accent border-accent/30"
                                : "bg-inset text-text-3 border-line-soft hover:border-line-strong"
                            }`}
                          >
                            Password
                          </button>
                        </div>
                        {sshAuthMethod === "key" ? (
                          <input
                            value={sshKeyPath}
                            onChange={(e) => setSshKeyPath(e.target.value)}
                            placeholder="~/.ssh/id_rsa (leave empty for SSH agent)"
                            className={inputCls(null)}
                          />
                        ) : (
                          <input
                            type="password"
                            value={sshPassword}
                            onChange={(e) => setSshPassword(e.target.value)}
                            placeholder="SSH password"
                            className={inputCls(null)}
                          />
                        )}
                      </FormField>
                    </div>
                  )}
                </div>
              </>
            )}

            {/* Result */}
            {testResult && (
              <div className="flex items-start gap-3 p-3 rounded border border-ok/25 bg-ok-soft animate-fade-in">
                <CheckCircle
                  size={14}
                  weight="fill"
                  className="text-ok shrink-0 mt-0.5"
                />
                <div className="min-w-0">
                  <div className="text-tiny tracking-wider uppercase font-semibold text-ok mb-1">
                    Connection successful
                  </div>
                  <div className="font-mono text-small text-ok/80 break-all leading-relaxed">
                    {testResult}
                  </div>
                </div>
              </div>
            )}
            {testError ? (
              <ConnectionErrorBox key={testError} error={testError} getConfig={buildConfig} />
            ) : submitted && !testResult && connectError && (
              <ConnectionErrorBox key={connectError.error} error={connectError.error} getConfig={() => connectError.config} />
            )}

            {/* Actions */}
            <div className="flex flex-col gap-2 pt-3">
              <button
                onClick={handleSaveAndConnect}
                disabled={connecting || !isValid}
                type="button"
                className="w-full flex items-center justify-center gap-2 h-10 rounded bg-accent text-bg text-small font-bold tracking-wider uppercase transition-all disabled:opacity-25 disabled:cursor-not-allowed active:scale-[0.99] hover:bg-accent-bright"
              >
                {connecting ? (
                  <CircleNotch size={13} className="animate-spin" />
                ) : (
                  <PlugsConnected size={13} weight="bold" />
                )}
                {initial ? "Save & Reconnect" : "Save & Connect"}
              </button>

              <div className="grid grid-cols-2 gap-2">
                <button
                  onClick={handleTest}
                  disabled={testing || !isValid}
                  type="button"
                  className="flex items-center justify-center gap-2 h-9 rounded border border-line-soft bg-panel hover:bg-hover hover:border-line-strong text-text-2 hover:text-text text-tiny tracking-wider uppercase font-semibold transition-all disabled:opacity-25 disabled:cursor-not-allowed"
                >
                  {testing ? (
                    <CircleNotch size={11} className="animate-spin" />
                  ) : (
                    <Lightning size={11} weight="bold" />
                  )}
                  Test
                </button>
                <button
                  onClick={handleSave}
                  disabled={saving || !isValid}
                  type="button"
                  className="flex items-center justify-center gap-2 h-9 rounded border border-line-soft bg-panel hover:bg-hover hover:border-line-strong text-text-2 hover:text-text text-tiny tracking-wider uppercase font-semibold transition-all disabled:opacity-25 disabled:cursor-not-allowed"
                >
                  {saving ? (
                    <CircleNotch size={11} className="animate-spin" />
                  ) : (
                    <FloppyDisk size={11} weight="bold" />
                  )}
                  Save Only
                </button>
              </div>

              <div className="text-center text-tiny text-text-4 mt-1 tracking-wider">
                ↵ TEST · ⌘↵ SAVE & CONNECT
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

function FieldLabel({ children }: { children: React.ReactNode }) {
  return <div className="label-eyebrow text-text-3 mb-1.5">{children}</div>;
}

function inputCls(error: string | null) {
  return `w-full h-9 px-3 rounded bg-inset border font-mono text-body text-text placeholder:text-text-4 transition-colors focus:bg-bg ${
    error
      ? "border-bad/50 focus:border-bad"
      : "border-line-soft focus:border-accent"
  }`;
}

function FormField({
  label,
  required,
  error,
  children,
}: {
  label: string;
  required?: boolean;
  error?: string | null;
  children: React.ReactNode;
}) {
  return (
    <div>
      <div className="flex items-baseline justify-between mb-1.5">
        <FieldLabel>
          {label}
          {required && <span className="text-accent ml-1">*</span>}
        </FieldLabel>
        {error && (
          <span className="text-tiny text-bad">{error}</span>
        )}
      </div>
      {children}
    </div>
  );
}

export function ConnectionErrorBox({ error, getConfig }: { error: string; getConfig: () => ConnectionConfig }) {
  const settings = useStore((s) => s.aiSettings);
  const [advice, setAdvice] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);

  async function askWhy() {
    if (!aiConfigured(settings)) {
      setAdvice("Set up an AI provider in Settings first.");
      return;
    }
    const config = getConfig();
    // Only non-secret parameters: never passwords, SSH keys or key paths.
    const details = config.db_type === "sqlite"
      ? "type: sqlite"
      : [
          `type: ${config.db_type}`,
          `host: ${config.host}`,
          `port: ${config.port}`,
          `sslmode: ${config.ssl_mode}`,
          `ssh tunnel: ${config.ssh_config?.enabled ? "on" : "off"}`,
        ].join("\n");
    setAsking(true);
    try {
      setAdvice(await aiTroubleshootConnection(error, details, settings));
    } catch (e) {
      setAdvice(`AI request failed: ${e}`);
    } finally {
      setAsking(false);
    }
  }

  return (
    <div className="flex items-start gap-3 p-3 rounded border border-bad/25 bg-bad-soft animate-fade-in">
      <XCircle size={14} weight="fill" className="text-bad shrink-0 mt-0.5" />
      <div className="min-w-0 flex-1">
        <div className="flex items-center justify-between gap-2 mb-1">
          <div className="text-tiny tracking-wider uppercase font-semibold text-bad">Connection failed</div>
          {advice === null && (
            <button
              type="button"
              onClick={askWhy}
              disabled={asking}
              className="flex items-center gap-1 text-tiny tracking-wider uppercase font-semibold text-accent hover:text-accent-bright disabled:opacity-50"
            >
              {asking ? <CircleNotch size={10} className="animate-spin" /> : <Sparkle size={10} weight="fill" />}
              Ask AI why
            </button>
          )}
        </div>
        <div className="font-mono text-small text-bad/80 break-all leading-relaxed">{error}</div>
        {advice !== null && (
          <div className="mt-2 pt-2 border-t border-bad/20 text-small text-text-2 leading-relaxed whitespace-pre-wrap selectable">
            {advice}
          </div>
        )}
      </div>
    </div>
  );
}
