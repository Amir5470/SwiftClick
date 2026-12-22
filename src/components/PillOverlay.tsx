import { useCallback, useEffect, useRef, useState } from "react";
import { motion } from "framer-motion";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Code2, Compass, StickyNote, Terminal } from "lucide-react";

type PillMode = "apps" | "vsc" | "browser" | "general";

interface AppSlot {
  id: "vscode" | "browser" | "terminal" | "notes";
  label: string;
  accent: string;
  Icon: typeof Code2;
}

const APP_SLOTS: AppSlot[] = [
  { id: "vscode", label: "VS Code", accent: "#60a5fa", Icon: Code2 },
  { id: "browser", label: "Browser", accent: "#a78bfa", Icon: Compass },
  { id: "terminal", label: "Terminal", accent: "#34d399", Icon: Terminal },
  { id: "notes", label: "Notes", accent: "#fbbf24", Icon: StickyNote },
];

export function PillOverlay() {
  const [mode, setMode] = useState<PillMode>("apps");
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [isOpen, setIsOpen] = useState(false);
  const openedAtRef = useRef(0);

  const hidePill = useCallback(() => {
    setIsOpen(false);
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

  // Listen for open/hide emissions from Rust
  useEffect(() => {
    let unlistenMode: (() => void) | undefined;
    let unlistenHide: (() => void) | undefined;

    listen<PillMode>("swiftclick-mode", (event) => {
      openedAtRef.current = Date.now();
      setMode(event.payload ?? "apps");
      setSelectedIndex(0);
      setIsOpen(true);
    }).then((fn) => {
      unlistenMode = fn;
    });

    listen("swiftclick-hide", () => {
      setIsOpen(false);
    }).then((fn) => {
      unlistenHide = fn;
    });

    return () => {
      unlistenMode?.();
      unlistenHide?.();
    };
  }, []);

  // Hide when clicking outside / losing window focus (ignore brief focus churn on open)
  useEffect(() => {
    const appWindow = getCurrentWindow();
    let unlisten: (() => void) | undefined;

    appWindow
      .onFocusChanged(({ payload: focused }) => {
        if (focused) {
          return;
        }
        if (Date.now() - openedAtRef.current < 250) {
          return;
        }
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
        hidePill();
        return;
      }

      if (mode !== "apps") {
        return;
      }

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
        if (slot) {
          launchApp(slot.id);
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [hidePill, launchApp, mode, selectedIndex]);

  return (
    <div className="pill-stage">
      <motion.div
        layout
        initial={false}
        animate={
          isOpen
            ? { opacity: 1, scale: 1, y: 0 }
            : { opacity: 0, scale: 0.9, y: 6 }
        }
        transition={
          isOpen
            ? { type: "spring", stiffness: 520, damping: 32, mass: 0.65 }
            : { duration: 0.08, ease: "easeOut" }
        }
        className="pill-container liquid-glass"
        role="toolbar"
        aria-label="SwiftClick App Switcher"
      >
        {mode === "apps" ? (
          APP_SLOTS.map((slot, index) => {
            const isSelected = index === selectedIndex;
            const Icon = slot.Icon;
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
                  <Icon size={20} strokeWidth={1.85} />
                </span>
                <span className="pill-slot-label">{slot.label}</span>
              </motion.button>
            );
          })
        ) : (
          <div className="pill-placeholder">Mode: {mode}</div>
        )}
      </motion.div>
    </div>
  );
}
