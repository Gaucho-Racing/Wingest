import { CircleAlert, CircleCheck, CircleDot, CircleMinus, CircleX, LoaderCircle } from "lucide-react";

export type Tone = "good" | "warning" | "serious" | "critical" | "idle" | "busy";

const icons = {
  good: CircleCheck,
  warning: CircleAlert,
  serious: CircleAlert,
  critical: CircleX,
  idle: CircleMinus,
  busy: LoaderCircle,
  live: CircleDot,
};

export function StatusLabel({ tone, children, live }: { tone: Tone; children: string; live?: boolean }) {
  const Icon = live ? icons.live : icons[tone];
  const cls = tone === "busy" ? "idle" : tone;
  return (
    <span className={`status ${cls}`}>
      <Icon className={tone === "busy" ? "spin" : undefined} />
      {children}
    </span>
  );
}
