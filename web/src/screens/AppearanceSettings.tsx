import { useContext, useRef, useState } from "react";
import type { Appearance as AppearanceChoice } from "../api/generated/Appearance";
import type { Settings } from "../api/types";
import { AppearanceContext, useSocket } from "../store";

const ACCENT_PRESETS: [string, string][] = [
  ["Amber", "#f2b33d"],
  ["Tangerine", "#f08a4b"],
  ["Coral", "#f07a72"],
  ["Rose", "#ef7fae"],
  ["Lilac", "#b59cf5"],
  ["Sky", "#6cb8f0"],
  ["Teal", "#4fc6b5"],
  ["Lime", "#a5cf5a"],
];

const SLIDER_KEYS = new Set(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"]);

function Segmented<T extends string>({
  options,
  value,
  onChange,
}: {
  options: [T, string][];
  value: T;
  onChange: (value: T) => void;
}) {
  return (
    <div className="segmented">
      {options.map(([option, label]) => (
        <button type="button" key={option} className={option === value ? "active" : ""} onClick={() => onChange(option)}>
          {label}
        </button>
      ))}
    </div>
  );
}

/** Each choice is saved at once, as in the desktop app, and seekd answers
 * with the theme resolved from it. */
export function AppearanceSettings({ settings }: { settings: Settings }) {
  const socket = useSocket();
  const resolved = useContext(AppearanceContext);
  const appearance = settings.appearance;
  const [accentText, setAccentText] = useState(appearance.accent ?? "");
  const [scale, setScale] = useState(appearance.font_scale);
  const [customFont, setCustomFont] = useState(typeof appearance.font === "object" ? appearance.font.custom : "");
  // Changes made before seekd echoes the last one build on each other, so a
  // quick second click doesn't send the first option's old value.
  const pending = useRef(appearance);
  const save = (next: Partial<AppearanceChoice>) => {
    pending.current = { ...pending.current, ...next };
    socket.send({ type: "UpdateSettings", data: { ...settings, appearance: pending.current } });
  };
  const saveScale = () => {
    if (scale !== pending.current.font_scale) save({ font_scale: scale });
  };
  const fontKind = typeof appearance.font === "object" ? "custom" : appearance.font;

  return (
    <div className="settings">
      <fieldset>
        <legend>Theme</legend>
        <div className="theme-cards">
          {(resolved?.themes ?? []).map((theme) => (
            <button
              type="button"
              key={theme.id}
              className={`theme-card${theme.id === resolved?.theme ? " active" : ""}`}
              onClick={() => save({ theme: theme.id })}
            >
              {theme.name}
            </button>
          ))}
        </div>
        <p className="muted small">Themes come from the machine seekd runs on, including TOML files in its themes folder.</p>
      </fieldset>

      <fieldset>
        <legend>Accent colour</legend>
        <div className="swatches">
          <button
            type="button"
            className={`swatch none${appearance.accent === null ? " active" : ""}`}
            title="The theme's own accent"
            onClick={() => save({ accent: null })}
          >
            Aa
          </button>
          {ACCENT_PRESETS.map(([name, hex]) => (
            <button
              type="button"
              key={hex}
              className={`swatch${appearance.accent === hex ? " active" : ""}`}
              style={{ background: hex }}
              title={name}
              aria-label={name}
              onClick={() => save({ accent: hex })}
            />
          ))}
        </div>
        <form
          className="inline"
          onSubmit={(event) => {
            event.preventDefault();
            if (/^#[0-9a-fA-F]{6}$/.test(accentText.trim())) save({ accent: accentText.trim().toLowerCase() });
          }}
        >
          <label className="muted small">
            The first circle keeps the theme's own accent. Or type a colour like #ff7a59 and press Enter:
            <input value={accentText} onChange={(event) => setAccentText(event.target.value)} placeholder="#ff7a59" />
          </label>
        </form>
      </fieldset>

      <fieldset>
        <legend>Contrast</legend>
        <Segmented
          options={[
            ["soft", "Soft"],
            ["standard", "Standard"],
            ["high", "High"],
          ]}
          value={appearance.contrast}
          onChange={(contrast) => save({ contrast })}
        />
      </fieldset>

      <fieldset>
        <legend>Corners</legend>
        <Segmented
          options={[
            ["square", "Square"],
            ["soft", "Soft"],
            ["round", "Round"],
          ]}
          value={appearance.corners}
          onChange={(corners) => save({ corners })}
        />
      </fieldset>

      <fieldset>
        <legend>Font</legend>
        <Segmented
          options={[
            ["bundled", "IBM Plex Sans"],
            ["system", "System"],
            ["custom", "Other"],
          ]}
          value={fontKind}
          onChange={(kind) => save({ font: kind === "custom" ? { custom: customFont } : kind })}
        />
        {fontKind === "custom" && (
          <form
            className="inline"
            onSubmit={(event) => {
              event.preventDefault();
              save({ font: { custom: customFont.trim() } });
            }}
          >
            <label className="muted small">
              Type the name of a font installed on this computer and press Enter.
              <input value={customFont} onChange={(event) => setCustomFont(event.target.value)} />
            </label>
          </form>
        )}
      </fieldset>

      <fieldset>
        <legend>Density</legend>
        <Segmented
          options={[
            ["compact", "Compact"],
            ["cozy", "Cozy"],
            ["roomy", "Roomy"],
          ]}
          value={appearance.density}
          onChange={(density) => save({ density })}
        />
      </fieldset>

      <fieldset>
        <legend>Text size</legend>
        <div className="scale">
          <span className="muted small">A</span>
          <input
            type="range"
            min={0.75}
            max={1.5}
            step={0.05}
            value={scale}
            onChange={(event) => setScale(Number(event.target.value))}
            // Saved when the slider is let go, not on every step of a drag.
            onPointerUp={saveScale}
            onPointerCancel={saveScale}
            onBlur={saveScale}
            onKeyUp={(event) => {
              if (SLIDER_KEYS.has(event.key)) saveScale();
            }}
          />
          <span className="large">A</span>
          <span className="muted">{Math.round(scale * 100)}%</span>
        </div>
        <div className="preview">
          <span className="muted">21:04</span>
          <span className="wordmark">seek</span>
          <span>This is how messages and lists look at this size.</span>
        </div>
      </fieldset>

      <fieldset>
        <legend>Motion</legend>
        <label className="check">
          <input type="checkbox" checked={appearance.reduce_motion} onChange={(event) => save({ reduce_motion: event.target.checked })} />
          Reduce motion: turns off pulsing and other animations.
        </label>
      </fieldset>
    </div>
  );
}
