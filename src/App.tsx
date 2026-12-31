import { useCallback, useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";
import { api, type AppInfo } from "./lib/api";
import { SignIn } from "./screens/SignIn";
import { Setup } from "./screens/Setup";
import { Dashboard } from "./screens/Dashboard";

export default function App() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [changingVehicle, setChangingVehicle] = useState(false);

  const reload = useCallback(async () => {
    setInfo(await api.appInfo());
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  if (!info) {
    return (
      <div className="center">
        <LoaderCircle className="spin muted" />
      </div>
    );
  }

  const configured = info.has_key && !!info.prefs.scope;
  const signOut = async () => {
    await api.signOut();
    await reload();
  };

  if (configured && !changingVehicle) {
    return <Dashboard info={info} onChangeVehicle={() => setChangingVehicle(true)} onReload={reload} />;
  }

  const cancel = configured ? () => setChangingVehicle(false) : undefined;

  if (!info.signed_in) {
    return <SignIn initialServer={info.server} onSignedIn={reload} onCancel={cancel} />;
  }

  return (
    <Setup
      info={info}
      onCancel={cancel}
      onDone={async () => {
        setChangingVehicle(false);
        await reload();
      }}
      onSignOut={signOut}
    />
  );
}
