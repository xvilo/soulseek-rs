import { memo, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type RefObject } from "react";
import { GROUPS, recentEmoji, search, type Emoji, type Group } from "../emoji";
import { Icon, type IconName } from "./Icon";

const RECENT = "Recently used";
const ICONS: IconName[] = ["smile", "hand", "paw", "coffee", "plane", "trophy", "lightbulb", "heart", "flag"];

interface Section extends Group {
  /** The place of its first emoji among all that are shown. */
  first: number;
}

function sectionsOf(groups: Group[]): Section[] {
  let first = 0;
  return groups.map((group) => {
    const section = { ...group, first };
    first += group.emoji.length;
    return section;
  });
}

export function EmojiPicker({
  phone,
  button,
  onPick,
  onClose,
}: {
  phone: boolean;
  /** Closes the picker itself, so a press on it is no press outside. */
  button: RefObject<HTMLElement | null>;
  onPick: (emoji: Emoji, stay: boolean) => void;
  onClose: (backToBox: boolean) => void;
}) {
  // Read once, so emoji don't move under the pointer.
  const [recent] = useState(recentEmoji);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState<number | null>(phone ? null : 0);
  const [category, setCategory] = useState(0);
  const element = useRef<HTMLDivElement>(null);
  const grid = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  /** The category to show once a search is cleared. */
  const jumpTo = useRef<number | null>(null);
  const id = useId();
  const searching = query.trim() !== "";

  const groups = useMemo(() => (recent.length > 0 ? [{ title: RECENT, emoji: recent }, ...GROUPS] : GROUPS), [recent]);
  const sections = useMemo(
    () => sectionsOf(searching ? [{ title: "", emoji: search(query).map((found) => found.emoji) }] : groups),
    [searching, query, groups],
  );
  const shown = useMemo(() => sections.flatMap((section) => section.emoji), [sections]);
  const highlighted = active === null ? undefined : shown[active];

  const close = useRef(onClose);
  useEffect(() => {
    close.current = onClose;
  });
  useEffect(() => {
    if (!phone) field.current?.focus();
    const pressed = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!element.current?.contains(target) && !button.current?.contains(target)) close.current(false);
    };
    const key = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") close.current(true);
    };
    document.addEventListener("pointerdown", pressed);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("pointerdown", pressed);
      document.removeEventListener("keydown", key);
    };
  }, [button, phone]);

  const headings = () => Array.from(grid.current?.querySelectorAll<HTMLElement>("section") ?? []);

  const jump = (index: number) => {
    setCategory(index);
    if (!phone) setActive(sections[index]!.first);
    grid.current?.scrollTo({ top: headings()[index]!.offsetTop });
  };

  useLayoutEffect(() => {
    if (searching) grid.current?.scrollTo({ top: 0 });
    else if (jumpTo.current !== null) {
      grid.current?.scrollTo({ top: headings()[jumpTo.current]!.offsetTop });
      jumpTo.current = null;
    }
  }, [searching, query]);

  const select = (index: number) => {
    if (searching) {
      jumpTo.current = index;
      setQuery("");
      setCategory(index);
      setActive(phone ? null : sectionsOf(groups)[index]!.first);
    } else jump(index);
  };

  const move = (index: number) => {
    setActive(index);
    document.getElementById(`${id}-${index}`)?.scrollIntoView({ block: "nearest" });
  };

  const moveRows = (by: 1 | -1) => {
    const style = grid.current?.querySelector(".emoji-cells");
    const columns = style ? getComputedStyle(style).gridTemplateColumns.split(" ").length : 1;
    const rows = sections.flatMap((section) =>
      Array.from({ length: Math.ceil(section.emoji.length / columns) }, (_, row) => ({
        first: section.first + row * columns,
        last: Math.min(section.first + (row + 1) * columns, section.first + section.emoji.length) - 1,
      })),
    );
    const at = rows.findIndex((row) => active! <= row.last);
    const next = rows[at + by];
    if (next) move(Math.min(next.first + active! - rows[at]!.first, next.last));
  };

  const pressed = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Tab") {
      const next = category + (event.shiftKey ? -1 : 1);
      if (!searching && groups[next]) jump(next);
    } else if (event.key === "Enter") {
      if (highlighted) onPick(highlighted, event.shiftKey || phone);
    } else if (event.key.startsWith("Arrow")) {
      if (shown.length === 0) return;
      if (active === null) move(sections[searching ? 0 : category]!.first);
      else if (event.key === "ArrowDown") moveRows(1);
      else if (event.key === "ArrowUp") moveRows(-1);
      else move(Math.max(0, Math.min(active + (event.key === "ArrowRight" ? 1 : -1), shown.length - 1)));
    } else return;
    event.preventDefault();
  };

  const placeOf = (target: EventTarget) => {
    const cell = (target as Element).closest<HTMLElement>("[data-place]");
    return cell ? Number(cell.dataset.place) : null;
  };

  return (
    <div className="popup emoji-picker" role="dialog" aria-label="Emoji" ref={element}>
      <label className="emoji-search">
        <Icon name="search" />
        <input
          ref={field}
          placeholder="Search emoji"
          aria-label="Search emoji"
          autoComplete="off"
          spellCheck={false}
          role="combobox"
          aria-expanded="true"
          aria-controls={`${id}-grid`}
          aria-activedescendant={highlighted ? `${id}-${active}` : undefined}
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setActive(phone ? null : 0);
            setCategory(0);
          }}
          onKeyDown={pressed}
        />
      </label>
      <div
        className="emoji-grid"
        id={`${id}-grid`}
        role="listbox"
        aria-label="Emoji"
        ref={grid}
        onScroll={(event) => {
          if (searching) return;
          const top = event.currentTarget.scrollTop;
          setCategory(Math.max(0, headings().findLastIndex((section) => section.offsetTop <= top + 1)));
        }}
        onPointerMove={(event) => {
          const place = event.pointerType === "touch" ? null : placeOf(event.target);
          if (place !== null && place !== active) setActive(place);
        }}
        onClick={(event) => {
          const place = placeOf(event.target);
          if (place !== null) onPick(shown[place]!, event.shiftKey || phone);
        }}
      >
        {shown.length === 0 ? (
          <p className="muted" role="status">
            No emoji found
          </p>
        ) : (
          sections.map((section) => (
            <Cells
              key={section.title}
              id={id}
              section={section}
              active={active !== null && active >= section.first && active < section.first + section.emoji.length ? active : null}
            />
          ))
        )}
      </div>
      <div className="emoji-name">
        {highlighted && (
          <>
            <span>{highlighted.name.charAt(0).toUpperCase() + highlighted.name.slice(1)}</span>
            <span className="muted">:{highlighted.codes[0]}:</span>
          </>
        )}
      </div>
      <div className="emoji-categories">
        {groups.map((group, index) => {
          const current = !searching && index === category;
          return (
            <button
              key={group.title}
              type="button"
              className={current ? "active" : undefined}
              title={group.title}
              aria-label={group.title}
              aria-pressed={current}
              tabIndex={-1}
              // Keeps the search focused.
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => select(index)}
            >
              <Icon name={group.title === RECENT ? "clock" : ICONS[index - (groups.length - GROUPS.length)]!} />
            </button>
          );
        })}
      </div>
    </div>
  );
}

const Cells = memo(function Cells({ id, section, active }: { id: string; section: Section; active: number | null }) {
  const heading = `${id}-of-${section.first}`;
  return (
    <section
      role="group"
      aria-labelledby={section.title ? heading : undefined}
      aria-label={section.title ? undefined : "Found"}
      style={{ "--rows": Math.ceil(section.emoji.length / 9) + 1 } as CSSProperties}
    >
      {section.title && <h3 id={heading}>{section.title}</h3>}
      <div className="emoji-cells">
        {section.emoji.map((emoji, index) => {
          const place = section.first + index;
          return (
            <div
              key={emoji.text}
              id={`${id}-${place}`}
              data-place={place}
              role="option"
              aria-label={emoji.name}
              aria-selected={place === active}
              className={`emoji${place === active ? " highlighted" : ""}`}
            >
              {emoji.text}
            </div>
          );
        })}
      </div>
    </section>
  );
});
