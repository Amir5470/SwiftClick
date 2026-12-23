import { FormEvent, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emitTo } from "@tauri-apps/api/event";
import { httpsCallable } from "firebase/functions";
import { CheckCircle2, KeyRound, Trash2 } from "lucide-react";
import { functions } from "../lib/firebase";

export type LicenseStatus = "active" | "revoked" | "expired" | "unactivated";

export interface CachedLicense {
  key: string;
  status: LicenseStatus;
  validatedAt: string;
}

const CACHE_KEY = "swiftclick_license_cache";

function readCachedLicense(): CachedLicense | null {
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    if (!raw) return null;
    return JSON.parse(raw) as CachedLicense;
  } catch {
    return null;
  }
}

function maskKey(key: string): string {
  if (key.length <= 8) return key;
  return `${key.slice(0, 4)}••••${key.slice(-4)}`;
}

async function emitLicenseState(status: LicenseStatus) {
  try {
    await emitTo("pill", "swiftclick-license", { status });
  } catch {
    // Ignore if pill window isn't ready yet.
  }
}

export function LicenseTab() {
  const [cached, setCached] = useState<CachedLicense | null>(() => readCachedLicense());
  const [licenseKey, setLicenseKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    emitLicenseState(cached?.status ?? "unactivated");
  }, [cached]);

  const handleActivate = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = licenseKey.trim();
    if (!trimmed) return;

    setBusy(true);
    setError(null);
    setNotice(null);

    try {
      let deviceHash: string;
      try {
        deviceHash = await invoke<string>("get_device_id");
      } catch {
        throw new Error(
          "Hardware UUID command (get_device_id) is not implemented in Rust yet.",
        );
      }

      const activate = httpsCallable<
        { licenseKey: string; deviceHash: string },
        { status: LicenseStatus }
      >(functions, "activateLicense");

      const result = await activate({ licenseKey: trimmed, deviceHash });
      const next: CachedLicense = {
        key: trimmed,
        status: result.data.status ?? "active",
        validatedAt: new Date().toISOString(),
      };

      localStorage.setItem(CACHE_KEY, JSON.stringify(next));
      setCached(next);
      setLicenseKey("");
      setNotice("License activated on this device.");
    } catch (err) {
      const msg =
        err instanceof Error ? err.message : "Could not activate license key.";
      setError(msg);
    } finally {
      setBusy(false);
    }
  };

  const handleClearCache = () => {
    localStorage.removeItem(CACHE_KEY);
    setCached(null);
    setNotice(null);
    setError(null);
  };

  const status = cached?.status ?? "unactivated";

  return (
    <>
      <header className="page-header">
        <h1 className="page-title">License</h1>
        <p className="page-subtitle">
          Activate this device with your SwiftClick license key (up to 3 devices).
        </p>
      </header>

      <section className="card">
        <div className="card-row">
          <div>
            <h2 className="card-title">Status</h2>
            <p className="card-desc">
              {cached
                ? `Key ${maskKey(cached.key)} · Verified ${new Date(cached.validatedAt).toLocaleDateString()}`
                : "No active license cached on this device."}
            </p>
          </div>
          <span className={`badge${status === "active" ? " is-success" : ""}`}>
            {status === "active" && <CheckCircle2 size={12} />}
            {status}
          </span>
        </div>

        {cached && (
          <div className="form-actions" style={{ marginTop: 12 }}>
            <button type="button" className="btn" onClick={handleClearCache}>
              <Trash2 size={13} />
              Remove Cached License
            </button>
          </div>
        )}
      </section>

      <section className="card">
        <form className="form-stack" onSubmit={handleActivate}>
          <label className="field">
            <span className="field-label">License Key</span>
            <input
              type="text"
              className="input mono"
              value={licenseKey}
              onChange={(e) => setLicenseKey(e.currentTarget.value)}
              placeholder="XXXX-XXXX-XXXX-XXXX"
              autoComplete="off"
              spellCheck={false}
            />
          </label>

          <div className="form-actions">
            <button type="submit" className="btn btn-primary" disabled={busy}>
              <KeyRound size={14} />
              {busy ? "Activating..." : "Activate Device"}
            </button>
          </div>
        </form>

        {notice && <div className="alert-success">{notice}</div>}
        {error && <div className="alert-error">{error}</div>}
      </section>
    </>
  );
}
