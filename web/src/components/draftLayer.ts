// The styled copy of a draft behind its field (DraftField.tsx, GEL-336). It
// shows only where its text runs exactly as the field's does; elsewhere the
// field shows its own. chat.css has the styles, by the classes set here.

/** The upright Inter, which the browser slants itself: as wide as it was
 * (index.css). */
const SLANTED = '16px "Gelabber Inter Slant"';
/** Words with a kerned pair, a ligature and looks that start inside them. */
const PROBE = ["AV", "ATo ", "ffi", "->1:1"];

export type DraftLayer = {
  /** For a changed draft, before the browser paints it. */
  sync: () => void;
  stop: () => void;
};

/** Keeps `layer` over the text of `field`, both in `box`. */
export function layDraft(
  box: HTMLElement,
  layer: HTMLElement,
  field: HTMLTextAreaElement,
): DraftLayer {
  const ended = new AbortController();
  const { signal } = ended;
  let fits = false;
  let slants = false;
  /** The letters the slanted font was last loaded for. */
  let asked = "";
  // An input method underlines what it is composing in the field's own text.
  let composing = false;

  const measure = () => {
    const font = getComputedStyle(field);
    fits = fillsField(box, font) && keepsWidth(box, font, "strong unit");
    slants =
      /^"?Gelabber Inter\b/.test(font.fontFamily) &&
      document.fonts.check(SLANTED) &&
      keepsWidth(box, font, "em");
  };
  const sync = () => {
    let slanted = "";
    for (const part of layer.querySelectorAll("[data-slant]"))
      slanted += part.textContent;
    const loaded = slanted === "" || document.fonts.check(SLANTED, slanted);
    // Not slanted until then, nor where it does not load.
    if (!loaded && slanted !== asked) {
      asked = slanted;
      document.fonts.load(SLANTED, slanted).then(remeasure, () => {});
    }
    box.classList.toggle("is-slanted", slants && loaded);
    const same =
      field.value === "" ||
      Math.abs(layer.scrollHeight - field.scrollHeight) <= 1;
    box.classList.toggle("is-styled", fits && same && !composing);
    scroll();
  };
  const scroll = () => {
    layer.scrollTop = field.scrollTop;
  };
  const remeasure = () => {
    if (signal.aborted) return;
    measure();
    sync();
  };

  remeasure();
  const resized = new ResizeObserver(sync);
  resized.observe(field);
  document.fonts.addEventListener("loadingdone", remeasure, { signal });
  field.addEventListener("scroll", scroll, { signal, passive: true });
  const compose = (on: boolean) => {
    if (on === composing) return;
    composing = on;
    sync();
  };
  field.addEventListener(
    "compositionupdate",
    // Not for a single accent, nor on a phone, whose keyboard composes
    // every word: the look would come and go while typing.
    ({ data }) => {
      const touch = window.matchMedia("(pointer: coarse)").matches;
      compose(!touch && data.length > 1);
    },
    { signal },
  );
  field.addEventListener("compositionend", () => compose(false), { signal });
  return {
    sync,
    stop() {
      ended.abort();
      resized.disconnect();
    },
  };
}

/** Whether text drawn in pieces with `look` is as wide as plain text. */
function keepsWidth(
  box: HTMLElement,
  font: CSSStyleDeclaration,
  look: string,
): boolean {
  const pieces = PROBE.map((text) => {
    const piece = document.createElement("span");
    piece.dataset.look = look;
    if (look === "em") piece.dataset.slant = "";
    piece.textContent = text;
    return piece;
  });
  return Math.abs(widthOf(box, font, pieces) - widthOf(box, font)) < 0.1;
}

function widthOf(
  box: HTMLElement,
  font: CSSStyleDeclaration,
  content: (Node | string)[] = [PROBE.join("")],
): number {
  const line = document.createElement("div");
  line.className = "is-slanted";
  line.append(...content);
  return probe(box, font, line, () => line.getBoundingClientRect().width);
}

/** Whether a `<textarea>` gives its text its whole width, as the copy does:
 * older iOS keeps 3px free on each side. */
function fillsField(box: HTMLElement, font: CSSStyleDeclaration): boolean {
  const field = document.createElement("textarea");
  field.value = PROBE.join("");
  field.style.width = `${widthOf(box, font) + 1}px`;
  field.style.whiteSpace = "pre-wrap";
  const height = probe(box, font, field, () => field.scrollHeight);
  return height < 1.5 * parseFloat(font.lineHeight);
}

/** What `read` finds while `element` is in the page, in the field's font. */
function probe<T>(
  box: HTMLElement,
  { fontFamily, fontSize, fontWeight, lineHeight }: CSSStyleDeclaration,
  element: HTMLElement,
  read: () => T,
): T {
  element.classList.add("lr-draft-probe");
  Object.assign(element.style, {
    fontFamily,
    fontSize,
    fontWeight,
    lineHeight,
    padding: "0",
  });
  element.inert = true;
  box.append(element);
  const found = read();
  element.remove();
  return found;
}
