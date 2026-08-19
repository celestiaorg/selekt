import type { CSSProperties, ReactNode } from "react";
import { useReveal } from "../hooks/useReveal";

interface RevealProps {
  children: ReactNode;
  className?: string;
  style?: CSSProperties;
  as?: keyof HTMLElementTagNameMap;
}

export function Reveal({
  children,
  className,
  style,
  as: Tag = "div",
}: RevealProps) {
  const ref = useReveal();
  return (
    // @ts-expect-error -- generic tag element ref
    <Tag ref={ref} className={`reveal ${className ?? ""}`} style={style}>
      {children}
    </Tag>
  );
}
