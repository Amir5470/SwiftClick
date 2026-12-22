import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  KeyRound,
  Settings,
  SlidersHorizontal,
  Sparkles,
  User,
  Zap,
} from "lucide-react";

type TabId = "general" | "settings" | "account" | "license";

const NAV_ITEMS: { id: TabId; label: string; Icon: typeof SlidersHorizontal }[] = [
  { id: "general", label: "General", Icon: SlidersHorizontal },
  { id: "settings", label: "Settings", Icon: Settings },
  { id: "account", label: "Account", Icon: User },
  { id: "license", label: "License", Icon: KeyRound },
];

const isMac =
  typeof navigator !== "undefined" &&
  /mac/i.test(navigator.userAgent || navigator.platform);

export function MainWindow() {
  const [activeTab, setActiveTab] = useState<TabId>("general");
  const [hotkeysEnabled, setHotkeysEnabled] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    invoke<boolean>("get_hotkeys_enabled")
      .then((enabled) => setHotkeysEnabled(enabled))
      .catch(() => {});

    let unlisten: (() => void) | undefined;
    listen<boolean>("hotkeys-state", (event) => {
      setHotkeysEnabled(event.payload);
    }).then((fn) => {
      unlisten = fn;
    });

    return () => {
      unlisten?.();
    };
  }, []);

  const handleToggleHotkeys = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    const next = !hotkeysEnabled;
    try {
      const updated = await invoke<boolean>("set_hotkeys_enabled", { enabled: next });
      setHotkeysEnabled(updated);
    } catch (err) {
      setError(typeof err === "string" ? err : "Could not update global shortcut.");
    } finally {
      setBusy(false);
    }
  };

  const handlePreviewPill = () => {
    invoke("show_pill", { mode: "apps" }).catch((err) => {
      console.error("Failed to open pill:", err);
    });
  };

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand">
          <div className="brand-mark">
            <Zap size={14} strokeWidth={2.4} />
          </div>
          <span className="brand-name">SwiftClick</span>
        </div>

        <nav className="nav-list" aria-label="Control panels">
          {NAV_ITEMS.map(({ id, label, Icon }) => (
            <button
              key={id}
              type="button"
              onClick={() => setActiveTab(id)}
              className={`nav-item${activeTab === id ? " is-active" : ""}`}
            >
              <Icon size={15} strokeWidth={1.85} />
              <span>{label}</span>
            </button>
          ))}
        </nav>

        <div className="sidebar-footer">
          <span className={`status-dot${hotkeysEnabled ? " is-active" : ""}`} />
          <span>{hotkeysEnabled ? "Shortcuts active" : "Shortcuts paused"}</span>
        </div>
      </aside>

      <main className="content">
        {activeTab === "general" && (
          <>
            <header className="page-header">
              <h1 className="page-title">General</h1>
              <p className="page-subtitle">
                Control the SwiftClick background service and global overlay.
              </p>
            </header>

            <section className="card">
              <div className="card-row">
                <div>
                  <h2 className="card-title">Global Hotkeys</h2>
                  <p className="card-desc">
                    Keep SwiftClick listening even after closing this window.
                  </p>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={hotkeysEnabled}
                  aria-label="Toggle global hotkeys"
                  onClick={handleToggleHotkeys}
                  disabled={busy}
                  className={`toggle${hotkeysEnabled ? " is-on" : ""}`}
                >
                  <span className="toggle-thumb" />
                </button>
              </div>
              {error && <div className="alert-error">{error}</div>}
            </section>

            <section className="card">
              <div className="card-row">
                <div>
                  <h2 className="card-title">Shortcuts</h2>
                  <p className="card-desc">
                    Press the shortcut anywhere to toggle the floating pill.
                  </p>
                </div>
                <button type="button" className="btn" onClick={handlePreviewPill}>
                  <Sparkles size={14} />
                  Preview Pill
                </button>
              </div>

              <div className="shortcut-list">
                <div className="shortcut-item">
                  <div className="shortcut-meta">
                    <span className="shortcut-name">App Switcher</span>
                    <span className="shortcut-desc">
                      VS Code, Browser, Terminal, Notes · Click or arrows
                    </span>
                  </div>
                  <div className="kbd-group">
                    <kbd className="kbd">{isMac ? "⌥ Option" : "Alt"}</kbd>
                    <kbd className="kbd">Space</kbd>
                  </div>
                </div>

                <div className="shortcut-item">
                  <div className="shortcut-meta">
                    <span className="shortcut-name">App Commands</span>
                    <span className="shortcut-desc">
                      Context-aware commands for the active window
                    </span>
                  </div>
                  <span className="badge">Coming next</span>
                </div>
              </div>
            </section>
          </>
        )}

        {activeTab === "settings" && (
          <>
            <header className="page-header">
              <h1 className="page-title">Settings</h1>
              <p className="page-subtitle">
                Customize shortcuts and pinned quick-launch apps.
              </p>
            </header>
            <section className="card empty-state">
              <span>Hotkey rebinding and custom pinned apps will live here.</span>
            </section>
          </>
        )}

        {activeTab === "account" && (
          <>
            <header className="page-header">
              <h1 className="page-title">Account</h1>
              <p className="page-subtitle">Sign in to sync your SwiftClick settings.</p>
            </header>
            <section className="card empty-state">
              <span>Firebase Auth will be initialized in this window only.</span>
            </section>
          </>
        )}

        {activeTab === "license" && (
          <>
            <header className="page-header">
              <h1 className="page-title">License</h1>
              <p className="page-subtitle">Manage device activation for SwiftClick.</p>
            </header>
            <section className="card empty-state">
              <span>License key activation and offline caching will live here.</span>
            </section>
          </>
        )}
      </main>
    </div>
  );
}
