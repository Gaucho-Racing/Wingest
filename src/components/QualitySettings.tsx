import type { Quality, Tier, VideoSettings } from "../lib/api";

const recordHeights = [720, 1080, 1440];
const liveHeights = [540, 720, 1080];
const frameRates = [30, 60];
const tiers: { value: Tier; label: string }[] = [
  { value: "standard", label: "Standard" },
  { value: "high", label: "High" },
  { value: "max", label: "Max" },
];

const bitsPerPixel: Record<"record" | "live", Record<Tier, number>> = {
  record: { standard: 0.06, high: 0.09, max: 0.14 },
  live: { standard: 0.05, high: 0.075, max: 0.1 },
};
const bitrateCap = { record: 50_000_000, live: 8_000_000 };

/** Mirrors `Quality::bitrate` in the backend, for display. */
export function bitrate(kind: "record" | "live", q: Quality): number {
  const width = Math.round((q.height * 16) / 9 / 2) * 2;
  return Math.min(width * q.height * q.fps * bitsPerPixel[kind][q.tier], bitrateCap[kind]);
}

export function mbps(bits: number): string {
  return `${(bits / 1_000_000).toFixed(bits < 10_000_000 ? 1 : 0)} Mbps`;
}

interface Props {
  value: VideoSettings;
  disabled: boolean;
  onChange: (video: VideoSettings) => void;
}

export function QualitySettings({ value, disabled, onChange }: Props) {
  return (
    <div className="quality">
      <QualityRow
        title="Recording"
        kind="record"
        heights={recordHeights}
        value={value.record}
        disabled={disabled}
        onChange={(record) => onChange({ ...value, record })}
      />
      <QualityRow
        title="Live"
        kind="live"
        heights={liveHeights}
        value={value.live}
        disabled={disabled}
        onChange={(live) => onChange({ ...value, live })}
      />
      {disabled && <p className="subtle">Stop recording and live to change quality.</p>}
    </div>
  );
}

function QualityRow(props: {
  title: string;
  kind: "record" | "live";
  heights: number[];
  value: Quality;
  disabled: boolean;
  onChange: (q: Quality) => void;
}) {
  const { value, disabled, onChange } = props;
  return (
    <div className="quality-row">
      <div className="quality-title">
        <span>{props.title}</span>
        <span className="mono subtle">{mbps(bitrate(props.kind, value))}</span>
      </div>
      <Choice
        options={props.heights.map((h) => ({ value: h, label: `${h}p` }))}
        value={value.height}
        disabled={disabled}
        onChange={(height) => onChange({ ...value, height })}
      />
      <Choice
        options={frameRates.map((f) => ({ value: f, label: `${f} fps` }))}
        value={value.fps}
        disabled={disabled}
        onChange={(fps) => onChange({ ...value, fps })}
      />
      <Choice options={tiers} value={value.tier} disabled={disabled} onChange={(tier) => onChange({ ...value, tier })} />
    </div>
  );
}

function Choice<T extends string | number>(props: {
  options: { value: T; label: string }[];
  value: T;
  disabled: boolean;
  onChange: (value: T) => void;
}) {
  return (
    <div className="segmented" role="group">
      {props.options.map((o) => (
        <button
          key={o.value}
          type="button"
          aria-pressed={props.value === o.value}
          disabled={props.disabled}
          onClick={() => props.onChange(o.value)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}
