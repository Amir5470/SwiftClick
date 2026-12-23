import { FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ArrowLeft,
  Clipboard,
  Code2,
  Compass,
  FolderUp,
  GitBranch,
  History,
  Maximize2,
  Minus,
  PanelLeft,
  PanelRight,
  Play,
  Plus,
  Save,
  Send,
  ShieldAlert,
  SkipBack,
  SkipForward,
  StickyNote,
  Terminal,
  Volume2,
  VolumeX,
  Wand2,
  Wrench,
} from "lucide-react";

type PillMode = "apps" | "vsc" | "browser" | "general";
type PillView = PillMode | "clipboard" | "terminal" | "shelf";

interface ActiveContext {
  mode: PillMode;
  appName: string;
  bundleId: string;
}

interface AudioState {
  volume: number;
  muted: boolean;
}

interface TerminalOutput {
  stdout: string;
  stderr: string;
  exit_code: number | null;
}

interface AppSlot {
  id: "vscode" | "browser" | "terminal" | "notes";
  label: string;
  accent: string;
  Icon: typeof Code2;
}

interface ShelfItem {
  name: string;
  path: string;
}

const APP_SLOTS: AppSlot[] = [
  { id: "vscode", label: "VS Code", accent: "#60a5fa", Icon: Code2 },
  { id: "browser", label: "Browser", accent: "#a78bfa", Icon: Compass },
  { id: "terminal", label: "Terminal", accent: "#34d399", Icon: Terminal },
  { id: "notes", label: "Notes", accent: "#fbbf24", Icon: StickyNote },
];

const VSC_ACTIONS = [
  { id: "vsc_save", label: "Save", kbd: "⌘S", Icon: Save },
  { id: "vsc_git", label: "Git", kbd: "^⇧G", Icon: GitBranch },
  { id: "vsc_terminal", label: "Terminal", kbd: "^`", Icon: Terminal },
  { id: "vsc_format", label: "Format", kbd: "⇧⌥F", Icon: Wand2 },
];

const BROWSER_ACTIONS = [
  { id: "browser_new_tab", label: "New Tab", kbd: "⌘T", Icon: Plus },
  { id: "browser_incognito", label: "Private", kbd: "⌘⇧N", Icon: ShieldAlert },
  { id: "browser_devtools", label: "DevTools", kbd: "⌘⌥I", Icon: Wrench },
  { id: "browser_reopen_tab", label: "Reopen", kbd: "⌘⇧T", Icon: History },
];

export function PillOverlay() {
  const [baseMode, setBaseMode] = useState<PillMode>("apps");
  const [view, setView] = useState<PillView>("apps");
  const [context, setContext] = useState<ActiveContext>({
    mode: "general",
    appName: "System",
    bundleId: "",
  });
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [isOpen, setIsOpen] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [appIcons, setAppIcons] = useState<Record<string, string>>({});
  const [failedIcons, setFailedIcons] = useState<Record<string, boolean>>({});
  const [audio, setAudio] = useState<AudioState>({ volume: 50, muted: false });

  // Sub-view state
  const [clipboardItems, setClipboardItems] = useState<string[]>([]);
  const [termInput, setTermInput] = useState("");
  const [termOutput, setTermOutput] = useState<string>("");
  const [termBusy, setTermBusy] = useState(false);
  const [shelfItems, setShelfItems] = useState<ShelfItem[]>([]);
  const [shelfDragOver, setShelfDragOver] = useState(false);

  const openedAtRef = useRef(0);
  const termInputRef = useRef<HTMLInputElement | null>(null);

  const loadIcons = useCallback(() => {
    invoke<Record<string, string>>("get_app_icons", {
      appIds: APP_SLOTS.map((slot) => slot.id),
    })
      .then((icons) => {
        setAppIcons(icons);
        setFailedIcons({});
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    loadIcons();
    let unlistenIcons: (() => void) | undefined;
    listen("swiftclick-icons-updated", () => {
      loadIcons();
    }).then((fn) => {
      unlistenIcons = fn;
    });
    return () => {
      unlistenIcons?.();
    };
  }, [loadIcons]);

  const hidePill = useCallback(() => {
    setIsOpen(false);
    setActionError(null);
    invoke("hide_pill").catch((err) => {
      console.error("Failed to hide pill:", err);
    });
  }, []);

  const launchApp = useCallback((appId: AppSlot["id"]) => {
    setIsOpen(false);
    invoke("launch_app", { appId }).catch((err) => {
      console.error(`Failed to launch ${appId}:`, err);
    });
  }, []);

  const switchView = useCallback((next: PillView) => {
    setActionError(null);
    setView(next);
    invoke("resize_pill", { view: next }).catch(() => {});

    if (next === "clipboard") {
      invoke<string[]>("get_clipboard_history")
        .then((items) => setClipboardItems(items))
        .catch(() => {});
    } else if (next === "terminal") {
      requestAnimationFrame(() => termInputRef.current?.focus());
    }
  }, []);

  const refreshAudio = useCallback(() => {
    invoke<AudioState>("get_audio_state")
      .then((next) => setAudio(next))
      .catch(() => {});
  }, []);

  const runAction = useCallback(
    async (action: string) => {
      setActionError(null);
      try {
        const res = await invoke<{ keepOpen: boolean }>("run_command_action", {
          action,
        });
        if (!res.keepOpen) {
          setIsOpen(false);
        } else if (action.startsWith("volume_")) {
          refreshAudio();
        }
      } catch (err) {
        setActionError(typeof err === "string" ? err : "Action failed.");
      }
    },
    [refreshAudio],
  );

  const handleVolumeChange = useCallback((nextVol: number) => {
    setAudio((prev) => ({ ...prev, volume: nextVol, muted: nextVol === 0 }));
    invoke<AudioState>("set_system_volume", { level: nextVol })
      .then((state) => setAudio(state))
      .catch(() => {});
  }, []);

  const handleToggleMute = useCallback(() => {
    invoke<AudioState>("toggle_system_mute")
      .then((state) => setAudio(state))
      .catch(() => {});
  }, []);

  const handleRunTerminal = async (event: FormEvent) => {
    event.preventDefault();
    if (!termInput.trim() || termBusy) return;
    setTermBusy(true);
    try {
      const out = await invoke<TerminalOutput>("run_mini_terminal", {
        command: termInput,
      });
      const combined = [out.stdout.trimEnd(), out.stderr.trimEnd()]
        .filter(Boolean)
        .join("\n");
      setTermOutput(combined || `Done (exit ${out.exit_code ?? 0})`);
    } catch (err) {
      setTermOutput(typeof err === "string" ? err : "Command failed.");
    } finally {
      setTermBusy(false);
    }
  };

  const handlePasteClip = (text: string) => {
    setIsOpen(false);
    invoke("copy_clipboard_item", { text, paste: true }).catch((err) => {
      setIsOpen(true);
      setActionError(typeof err === "string" ? err : "Could not paste item.");
    });
  };

  // Listen for open/hide/context emissions from Rust
  useEffect(() => {
    let unlistenMode: (() => void) | undefined;
    let unlistenContext: (() => void) | undefined;
    let unlistenHide: (() => void) | undefined;

    listen<PillMode>("swiftclick-mode", (event) => {
      openedAtRef.current = Date.now();
      const nextMode = event.payload ?? "apps";
      setBaseMode(nextMode);
      setView(nextMode);
      setSelectedIndex(0);
      setActionError(null);
      setIsOpen(true);
      if (nextMode === "general") {
        refreshAudio();
      }
    }).then((fn) => {
      unlistenMode = fn;
    });

    listen<ActiveContext>("swiftclick-context", (event) => {
      if (event.payload) {
        setContext(event.payload);
      }
    }).then((fn) => {
      unlistenContext = fn;
    });

    listen("swiftclick-hide", () => {
      setIsOpen(false);
    }).then((fn) => {
      unlistenHide = fn;
    });

    return () => {
      unlistenMode?.();
      unlistenContext?.();
      unlistenHide?.();
    };
  }, [refreshAudio]);

  // Listen for native Tauri drag-drop events while in shelf view
  useEffect(() => {
    const appWindow = getCurrentWindow();
    let unlisten: (() => void) | undefined;

    appWindow
      .onDragDropEvent((event) => {
        if (event.payload.type === "over") {
          setShelfDragOver(true);
        } else if (event.payload.type === "drop") {
          setShelfDragOver(false);
          const dropped = event.payload.paths.map((p) => ({
            path: p,
            name: p.split(/[/\\]/).pop() || p,
          }));
          if (dropped.length > 0) {
            setShelfItems((prev) => {
              const seen = new Set(prev.map((i) => i.path));
              return [...dropped.filter((d) => !seen.has(d.path)), ...prev].slice(0, 12);
            });
          }
        } else {
          setShelfDragOver(false);
        }
      })
      .then((fn) => {
        unlisten = fn;
      });

    return () => {
      unlisten?.();
    };
  }, []);

  // Hide when clicking outside / losing focus (ignore brief churn on open)
  useEffect(() => {
    const appWindow = getCurrentWindow();
    let unlisten: (() => void) | undefined;

    appWindow
      .onFocusChanged(({ payload: focused }) => {
        if (focused) return;
        if (Date.now() - openedAtRef.current < 260) return;
        hidePill();
      })
      .then((fn) => {
        unlisten = fn;
      });

    return () => {
      unlisten?.();
    };
  }, [hidePill]);

  // Keyboard navigation
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        if (view === "clipboard" || view === "terminal" || view === "shelf") {
          switchView(baseMode);
        } else {
          hidePill();
        }
        return;
      }

      if (view !== "apps") return;

      if (event.key === "ArrowRight" || (event.key === "Tab" && !event.shiftKey)) {
        event.preventDefault();
        setSelectedIndex((prev) => (prev + 1) % APP_SLOTS.length);
      } else if (
        event.key === "ArrowLeft" ||
        (event.key === "Tab" && event.shiftKey)
      ) {
        event.preventDefault();
        setSelectedIndex((prev) => (prev - 1 + APP_SLOTS.length) % APP_SLOTS.length);
      } else if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        const slot = APP_SLOTS[selectedIndex];
        if (slot) launchApp(slot.id);
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [baseMode, hidePill, launchApp, selectedIndex, switchView, view]);

  const showHeader = view !== "apps";
  const headerTitle =
    view === "clipboard"
      ? "Clipboard"
      : view === "terminal"
        ? "Mini Terminal"
        : view === "shelf"
          ? "File Shelf"
          : context.appName;

  const isSubView = view === "clipboard" || view === "terminal" || view === "shelf";

  return (
    <div
      className="pill-stage"
      onClick={(event) => {
        if (event.target === event.currentTarget) {
          hidePill();
        }
      }}
    >
      <motion.div
        layout
        initial={false}
        animate={
          isOpen ? { opacity: 1, scale: 1, y: 0 } : { opacity: 0, scale: 0.92, y: 6 }
        }
        transition={
          isOpen
            ? { type: "spring", stiffness: 520, damping: 32, mass: 0.65 }
            : { duration: 0.08, ease: "easeOut" }
        }
        className={`pill-container liquid-glass${view === "apps" ? "" : " is-expanded"}`}
        role="toolbar"
        aria-label="SwiftClick Overlay"
      >
        {showHeader && (
          <div className="pill-header">
            <div className="pill-header-left">
              {isSubView && (
                <button
                  type="button"
                  className="pill-icon-btn"
                  onClick={() => switchView(baseMode)}
                  aria-label="Back"
                >
                  <ArrowLeft size={13} />
                </button>
              )}
              <span className="pill-header-title">{headerTitle}</span>
            </div>
            <span className="pill-header-tag">
              {view === "vsc"
                ? "Code"
                : view === "browser"
                  ? "Browser"
                  : isSubView
                    ? "Tool"
                    : "General"}
            </span>
          </div>
        )}

        <AnimatePresence mode="wait" initial={false}>
          {view === "apps" && (
            <motion.div
              key="apps"
              className="pill-apps-row"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.1 }}
            >
              {APP_SLOTS.map((slot, index) => {
                const isSelected = index === selectedIndex;
                const Icon = slot.Icon;
                const iconSrc = failedIcons[slot.id] ? undefined : appIcons[slot.id];
                return (
                  <motion.button
                    key={slot.id}
                    type="button"
                    layout
                    whileTap={{ scale: 0.93 }}
                    onMouseEnter={() => setSelectedIndex(index)}
                    onClick={() => launchApp(slot.id)}
                    className={`pill-slot${isSelected ? " is-selected" : ""}`}
                    aria-label={`Open ${slot.label}`}
                  >
                    {isSelected && (
                      <motion.span
                        layoutId="pill-slot-highlight"
                        className="pill-slot-highlight"
                        transition={{ type: "spring", stiffness: 500, damping: 34 }}
                      />
                    )}
                    <span
                      className="pill-slot-icon"
                      style={{
                        color: isSelected ? slot.accent : "rgba(255, 255, 255, 0.72)",
                      }}
                    >
                      {iconSrc ? (
                        <img
                          src={iconSrc}
                          alt=""
                          className="pill-slot-app-icon"
                          draggable={false}
                          onError={() =>
                            setFailedIcons((prev) => ({ ...prev, [slot.id]: true }))
                          }
                        />
                      ) : (
                        <Icon size={20} strokeWidth={1.85} />
                      )}
                    </span>
                    <span className="pill-slot-label">{slot.label}</span>
                  </motion.button>
                );
              })}
            </motion.div>
          )}

          {view === "vsc" && (
            <motion.div
              key="vsc"
              className="pill-grid-2x2"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.1 }}
            >
              {VSC_ACTIONS.map(({ id, label, kbd, Icon }) => (
                <button
                  key={id}
                  type="button"
                  className="pill-action-tile"
                  onClick={() => runAction(id)}
                >
                  <Icon size={16} strokeWidth={1.85} />
                  <span className="pill-action-label">{label}</span>
                  <span className="pill-action-kbd">{kbd}</span>
                </button>
              ))}
            </motion.div>
          )}

          {view === "browser" && (
            <motion.div
              key="browser"
              className="pill-stack"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.1 }}
            >
              <div className="pill-grid-2x2">
                {BROWSER_ACTIONS.map(({ id, label, kbd, Icon }) => (
                  <button
                    key={id}
                    type="button"
                    className="pill-action-tile"
                    onClick={() => runAction(id)}
                  >
                    <Icon size={16} strokeWidth={1.85} />
                    <span className="pill-action-label">{label}</span>
                    <span className="pill-action-kbd">{kbd}</span>
                  </button>
                ))}
              </div>
              <div className="pill-zoom-bar">
                <span className="pill-zoom-label">Zoom</span>
                <div className="pill-zoom-controls">
                  <button
                    type="button"
                    className="pill-mini-btn"
                    onClick={() => runAction("browser_zoom_out")}
                    aria-label="Zoom out"
                  >
                    <Minus size={13} />
                  </button>
                  <button
                    type="button"
                    className="pill-mini-btn pill-mini-reset"
                    onClick={() => runAction("browser_zoom_reset")}
                  >
                    100%
                  </button>
                  <button
                    type="button"
                    className="pill-mini-btn"
                    onClick={() => runAction("browser_zoom_in")}
                    aria-label="Zoom in"
                  >
                    <Plus size={13} />
                  </button>
                </div>
              </div>
            </motion.div>
          )}

          {view === "general" && (
            <motion.div
              key="general"
              className="pill-stack"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.1 }}
            >
              <div className="pill-seg-row">
                <button
                  type="button"
                  className="pill-seg-btn"
                  onClick={() => runAction("snap_left")}
                >
                  <PanelLeft size={14} />
                  Left
                </button>
                <button
                  type="button"
                  className="pill-seg-btn"
                  onClick={() => runAction("snap_max")}
                >
                  <Maximize2 size={14} />
                  Max
                </button>
                <button
                  type="button"
                  className="pill-seg-btn"
                  onClick={() => runAction("snap_right")}
                >
                  <PanelRight size={14} />
                  Right
                </button>
              </div>

              <div className="pill-audio-bar">
                <div className="pill-media-controls">
                  <button
                    type="button"
                    className="pill-icon-btn"
                    onClick={() => runAction("media_prev")}
                    aria-label="Previous track"
                  >
                    <SkipBack size={13} />
                  </button>
                  <button
                    type="button"
                    className="pill-icon-btn"
                    onClick={() => runAction("media_play_pause")}
                    aria-label="Play or pause"
                  >
                    <Play size={13} />
                  </button>
                  <button
                    type="button"
                    className="pill-icon-btn"
                    onClick={() => runAction("media_next")}
                    aria-label="Next track"
                  >
                    <SkipForward size={13} />
                  </button>
                </div>

                <div className="pill-volume-wrap">
                  <button
                    type="button"
                    className="pill-icon-btn"
                    onClick={handleToggleMute}
                    aria-label={audio.muted ? "Unmute" : "Mute"}
                  >
                    {audio.muted || audio.volume === 0 ? (
                      <VolumeX size={14} />
                    ) : (
                      <Volume2 size={14} />
                    )}
                  </button>
                  <input
                    type="range"
                    min={0}
                    max={100}
                    value={audio.muted ? 0 : audio.volume}
                    onChange={(e) => handleVolumeChange(Number(e.target.value))}
                    className="pill-slider"
                    aria-label="System volume"
                  />
                </div>
              </div>

              <div className="pill-seg-row">
                <button
                  type="button"
                  className="pill-seg-btn"
                  onClick={() => switchView("clipboard")}
                >
                  <Clipboard size={13} />
                  Clipboard
                </button>
                <button
                  type="button"
                  className="pill-seg-btn"
                  onClick={() => switchView("terminal")}
                >
                  <Terminal size={13} />
                  Terminal
                </button>
                <button
                  type="button"
                  className="pill-seg-btn"
                  onClick={() => switchView("shelf")}
                >
                  <FolderUp size={13} />
                  Shelf
                </button>
              </div>
            </motion.div>
          )}

          {view === "clipboard" && (
            <motion.div
              key="clipboard"
              className="pill-subview"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.1 }}
            >
              {clipboardItems.length === 0 ? (
                <div className="pill-empty">Copy text anywhere to see history here.</div>
              ) : (
                clipboardItems.map((item, idx) => (
                  <button
                    key={`${idx}-${item.slice(0, 16)}`}
                    type="button"
                    className="pill-clip-item"
                    onClick={() => handlePasteClip(item)}
                  >
                    {item.replace(/\s+/g, " ").slice(0, 90)}
                  </button>
                ))
              )}
            </motion.div>
          )}

          {view === "terminal" && (
            <motion.div
              key="terminal"
              className="pill-subview"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.1 }}
            >
              <form className="pill-term-form" onSubmit={handleRunTerminal}>
                <input
                  ref={termInputRef}
                  type="text"
                  className="pill-term-input mono"
                  value={termInput}
                  onChange={(e) => setTermInput(e.target.value)}
                  placeholder="ls -la"
                  autoComplete="off"
                  spellCheck={false}
                />
                <button type="submit" className="pill-mini-btn" disabled={termBusy}>
                  Run
                </button>
              </form>
              <pre className="pill-term-out mono">
                {termOutput || "Output appears here."}
              </pre>
            </motion.div>
          )}

          {view === "shelf" && (
            <motion.div
              key="shelf"
              className="pill-subview"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.1 }}
            >
              <div className={`pill-dropzone${shelfDragOver ? " is-over" : ""}`}>
                <span>
                  {shelfItems.length === 0
                    ? "Drop files here to keep them handy"
                    : `${shelfItems.length} file${shelfItems.length === 1 ? "" : "s"} on shelf`}
                </span>
                <button
                  type="button"
                  className="pill-mini-btn"
                  onClick={() => runAction("open_airdrop")}
                >
                  <Send size={12} />
                  AirDrop
                </button>
              </div>
              {shelfItems.map((file) => (
                <button
                  key={file.path}
                  type="button"
                  className="pill-clip-item"
                  onClick={() =>
                    invoke("reveal_file_in_finder", { path: file.path }).catch(() => {})
                  }
                >
                  {file.name}
                </button>
              ))}
            </motion.div>
          )}
        </AnimatePresence>

        {actionError && <div className="pill-error">{actionError}</div>}
      </motion.div>
    </div>
  );
}
