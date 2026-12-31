import { useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";
import { api, message, serverLabel, type AppInfo, type Org, type Profile, type Vehicle } from "../lib/api";
import { Wordmark } from "../components/Wordmark";

interface Props {
  info: AppInfo;
  onDone: () => void;
  onCancel?: () => void;
  onSignOut: () => void;
}

export function Setup({ info, onDone, onCancel, onSignOut }: Props) {
  const [profile, setProfile] = useState<Profile | null>(null);
  const [orgs, setOrgs] = useState<Org[] | null>(null);
  const [org, setOrg] = useState<string | null>(info.prefs.org_id);
  const [vehicles, setVehicles] = useState<Vehicle[] | null>(null);
  const [vehicle, setVehicle] = useState<string | null>(info.prefs.vehicle_id);
  const [canManage, setCanManage] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    Promise.all([api.me(), api.orgs()])
      .then(([p, o]) => {
        setProfile(p);
        setOrgs(o);
        if (o.length === 1) setOrg(o[0].id);
      })
      .catch((e) => setError(message(e)));
  }, []);

  useEffect(() => {
    setVehicles(null);
    setCanManage(null);
    if (!org) return;
    Promise.all([api.vehicles(org), api.canManageDevices(org)])
      .then(([v, m]) => {
        setVehicles(v);
        setCanManage(m);
        setVehicle((current) => (v.some((x) => x.id === current) ? current : v.length === 1 ? v[0].id : null));
      })
      .catch((e) => setError(message(e)));
  }, [org]);

  async function submit() {
    if (!org || !vehicle) return;
    setBusy(true);
    setError(null);
    try {
      await api.setUpDevice(org, vehicle);
      onDone();
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }

  const first = profile?.first_name?.trim();
  const deviceName = first ? `${first}'s ${info.computer_name}` : info.computer_name;

  return (
    <div className="center">
      <div className="card wide">
        <div className="row between">
          <Wordmark />
          <span className="subtle">{serverLabel[info.server]}</span>
        </div>
        <div>
          <h1>Choose a vehicle</h1>
          <p className="muted">
            This PC becomes a device in the organization and uploads to the vehicle you pick. Signing in on this PC
            again reuses the same device.
          </p>
        </div>

        <div className="field">
          <label>Organization</label>
          <div className="picklist" role="listbox">
            {orgs === null && <div className="empty">Loading…</div>}
            {orgs?.length === 0 && <div className="empty">You aren't in any organizations yet.</div>}
            {orgs?.map((o) => (
              <button key={o.id} role="option" aria-selected={org === o.id} onClick={() => setOrg(o.id)}>
                <span>{o.name}</span>
                <span className="mono subtle">{o.slug}</span>
              </button>
            ))}
          </div>
        </div>

        {org && (
          <div className="field">
            <label>Vehicle</label>
            <div className="picklist" role="listbox">
              {vehicles === null && <div className="empty">Loading…</div>}
              {vehicles?.length === 0 && <div className="empty">This organization has no active vehicles.</div>}
              {vehicles?.map((v) => (
                <button key={v.id} role="option" aria-selected={vehicle === v.id} onClick={() => setVehicle(v.id)}>
                  <span>{v.name}</span>
                  <span className="mono subtle">{v.slug}</span>
                </button>
              ))}
            </div>
          </div>
        )}

        <dl className="kv">
          <dt>Device</dt>
          <dd>{deviceName}</dd>
          <dt>Hardware ID</dt>
          <dd className="mono">{info.hardware_id}</dd>
        </dl>

        {canManage === false && (
          <p className="error">You need permission to manage devices in this organization. Ask an owner for it.</p>
        )}
        {error && <p className="error">{error}</p>}

        <div className="row between">
          <button className="link" onClick={onSignOut}>
            Sign out
          </button>
          <div className="row">
            {onCancel && (
              <button className="btn" onClick={onCancel}>
                Cancel
              </button>
            )}
            <button className="btn primary" disabled={!org || !vehicle || !canManage || busy} onClick={submit}>
              {busy && <LoaderCircle className="spin" />}
              Set up this PC
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
