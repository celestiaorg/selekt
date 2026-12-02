import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

const DELAY_MS = 450;
const GAP = 6;
const MARGIN = 8;

/**
 * App-wide replacement for native `title` tooltips. On hover, an element's
 * `title` is moved to `data-tip` (suppressing the OS tooltip) and rendered
 * as a themed popover instead, so plain `title="..."` keeps working everywhere.
 */
export function Tooltips() {
  const [tip, setTip] = useState<{ text: string; rect: DOMRect } | null>(null);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let timer = 0;
    let current: Element | null = null;

    const hide = () => {
      clearTimeout(timer);
      current = null;
      setTip(null);
    };

    const onOver = (e: PointerEvent) => {
      const el = (e.target as Element).closest?.("[title], [data-tip]") ?? null;
      if (el === current) return;
      hide();
      if (!el) return;

      const title = el.getAttribute("title");
      if (title !== null) {
        const prev = el.getAttribute("data-tip");
        el.removeAttribute("title");
        el.setAttribute("data-tip", title);
        const label = el.getAttribute("aria-label");
        if ((label === null || label === prev) && !el.textContent?.trim()) {
          el.setAttribute("aria-label", title);
        }
      }

      const text = el.getAttribute("data-tip");
      if (!text) return;
      current = el;
      timer = window.setTimeout(() => {
        if (current === el && el.isConnected) setTip({ text, rect: el.getBoundingClientRect() });
      }, DELAY_MS);
    };

    const onOut = (e: PointerEvent) => {
      if (!e.relatedTarget) hide();
    };

    document.addEventListener("pointerover", onOver);
    document.addEventListener("pointerout", onOut);
    window.addEventListener("pointerdown", hide, true);
    window.addEventListener("wheel", hide, true);
    window.addEventListener("scroll", hide, true);
    window.addEventListener("keydown", hide, true);
    window.addEventListener("blur", hide);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("pointerover", onOver);
      document.removeEventListener("pointerout", onOut);
      window.removeEventListener("pointerdown", hide, true);
      window.removeEventListener("wheel", hide, true);
      window.removeEventListener("scroll", hide, true);
      window.removeEventListener("keydown", hide, true);
      window.removeEventListener("blur", hide);
    };
  }, []);

  useLayoutEffect(() => {
    const node = ref.current;
    if (!tip || !node) return;
    const { width, height } = node.getBoundingClientRect();
    const r = tip.rect;
    let top = r.bottom + GAP;
    if (top + height > window.innerHeight - MARGIN) top = Math.max(MARGIN, r.top - GAP - height);
    const left = Math.min(
      Math.max(MARGIN, r.left + r.width / 2 - width / 2),
      window.innerWidth - width - MARGIN,
    );
    node.style.left = `${left}px`;
    node.style.top = `${top}px`;
  }, [tip]);

  if (!tip) return null;
  return createPortal(
    <div
      ref={ref}
      role="tooltip"
      className="fixed left-0 top-0 z-[10000] pointer-events-none max-w-[360px] rounded border border-line-strong bg-panel-2 px-2 py-1 font-mono text-tiny text-text-2 whitespace-pre-wrap break-words line-clamp-[12] shadow-[0_8px_24px_rgba(0,0,0,0.45)] animate-fade-in"
    >
      {tip.text}
    </div>,
    document.body,
  );
}
