import { FormEvent, useEffect, useState } from "react";
import {
  User,
  createUserWithEmailAndPassword,
  onAuthStateChanged,
  signInWithEmailAndPassword,
  signOut,
} from "firebase/auth";
import { LogOut } from "lucide-react";
import { auth } from "../lib/firebase";

type AuthMode = "signin" | "signup";

export function AccountTab() {
  const [user, setUser] = useState<User | null>(auth.currentUser);
  const [authMode, setAuthMode] = useState<AuthMode>("signin");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    return onAuthStateChanged(auth, (nextUser) => {
      setUser(nextUser);
    });
  }, []);

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (!email.trim() || !password) return;

    setBusy(true);
    setError(null);
    try {
      if (authMode === "signin") {
        await signInWithEmailAndPassword(auth, email.trim(), password);
      } else {
        await createUserWithEmailAndPassword(auth, email.trim(), password);
      }
      setPassword("");
    } catch (err) {
      const msg =
        err instanceof Error ? err.message.replace(/^Firebase:\s*/i, "") : "Authentication failed.";
      setError(msg);
    } finally {
      setBusy(false);
    }
  };

  const handleSignOut = async () => {
    setBusy(true);
    setError(null);
    try {
      await signOut(auth);
    } catch (err) {
      const msg = err instanceof Error ? err.message : "Could not sign out.";
      setError(msg);
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <header className="page-header">
        <h1 className="page-title">Account</h1>
        <p className="page-subtitle">
          Sign in to link your SwiftClick account and license.
        </p>
      </header>

      {user ? (
        <section className="card">
          <div className="card-row">
            <div>
              <h2 className="card-title">{user.email ?? "Signed in"}</h2>
              <p className="card-desc mono">UID: {user.uid}</p>
            </div>
            <button type="button" className="btn" onClick={handleSignOut} disabled={busy}>
              <LogOut size={14} />
              Sign Out
            </button>
          </div>
          {error && <div className="alert-error">{error}</div>}
        </section>
      ) : (
        <section className="card">
          <div className="tab-switch" role="tablist" aria-label="Authentication mode">
            <button
              type="button"
              role="tab"
              aria-selected={authMode === "signin"}
              onClick={() => {
                setAuthMode("signin");
                setError(null);
              }}
              className={`tab-pill${authMode === "signin" ? " is-active" : ""}`}
            >
              Sign In
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={authMode === "signup"}
              onClick={() => {
                setAuthMode("signup");
                setError(null);
              }}
              className={`tab-pill${authMode === "signup" ? " is-active" : ""}`}
            >
              Create Account
            </button>
          </div>

          <form className="form-stack" onSubmit={handleSubmit}>
            <label className="field">
              <span className="field-label">Email</span>
              <input
                type="email"
                className="input"
                value={email}
                onChange={(e) => setEmail(e.currentTarget.value)}
                placeholder="you@example.com"
                autoComplete="email"
                required
              />
            </label>

            <label className="field">
              <span className="field-label">Password</span>
              <input
                type="password"
                className="input"
                value={password}
                onChange={(e) => setPassword(e.currentTarget.value)}
                placeholder="••••••••"
                autoComplete={authMode === "signin" ? "current-password" : "new-password"}
                required
              />
            </label>

            <div className="form-actions">
              <button type="submit" className="btn btn-primary" disabled={busy}>
                {busy
                  ? "Working..."
                  : authMode === "signin"
                    ? "Sign In"
                    : "Create Account"}
              </button>
            </div>
          </form>

          {error && <div className="alert-error">{error}</div>}
        </section>
      )}
    </>
  );
}
