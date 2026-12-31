import { useState, type FormEvent } from "react";
import { LoaderCircle } from "lucide-react";
import { api, message, serverLabel, type Server } from "../lib/api";
import { Wordmark } from "../components/Wordmark";

interface Props {
  initialServer: Server;
  onSignedIn: () => void;
  onCancel?: () => void;
}

export function SignIn({ initialServer, onSignedIn, onCancel }: Props) {
  const [server, setServer] = useState<Server>(initialServer);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await api.signIn(server, email, password);
      onSignedIn();
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="center">
      <form className="card" onSubmit={submit}>
        <Wordmark />
        <div>
          <h1>Sign in to Mapache</h1>
          <p className="muted">
            {onCancel
              ? "Sign in to choose another vehicle. This PC keeps uploading in the meantime."
              : "Send F1 25 telemetry, recordings, and live video to a vehicle."}
          </p>
        </div>
        <div className="field">
          <label>Server</label>
          <div className="segmented" role="group">
            {(Object.keys(serverLabel) as Server[]).map((s) => (
              <button key={s} type="button" aria-pressed={server === s} onClick={() => setServer(s)}>
                {serverLabel[s]}
              </button>
            ))}
          </div>
        </div>
        <div className="field">
          <label htmlFor="email">Email</label>
          <input
            id="email"
            className="input"
            type="email"
            autoComplete="username"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            required
            autoFocus
          />
        </div>
        <div className="field">
          <label htmlFor="password">Password</label>
          <input
            id="password"
            className="input"
            type="password"
            autoComplete="current-password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            required
          />
        </div>
        {error && <p className="error">{error}</p>}
        <div className="row" style={{ justifyContent: "flex-end" }}>
          {onCancel && (
            <button className="btn" type="button" onClick={onCancel}>
              Cancel
            </button>
          )}
          <button className="btn primary" type="submit" disabled={busy || !email || !password}>
            {busy && <LoaderCircle className="spin" />}
            Sign in
          </button>
        </div>
      </form>
    </div>
  );
}
