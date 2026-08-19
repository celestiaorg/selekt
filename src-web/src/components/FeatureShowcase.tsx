import type { CSSProperties, ReactNode } from "react";
import { Reveal } from "./Reveal";

interface FeatureShowcaseProps {
  label: string;
  title: string;
  description: ReactNode;
  detail?: ReactNode;
  imageSrc: string;
  imageAlt: string;
  imageFrom: "left" | "right";
  imageStyle?: CSSProperties;
  reversed?: boolean;
  compactDescription?: boolean;
}

export function FeatureShowcase({
  label,
  title,
  description,
  detail,
  imageSrc,
  imageAlt,
  imageFrom,
  imageStyle,
  reversed,
  compactDescription,
}: FeatureShowcaseProps) {
  return (
    <Reveal className={`feat-showcase${reversed ? " reverse" : ""}`}>
      <div className="feat-showcase-text">
        <div className="feat-showcase-card">
          <div className="split-label">{label}</div>
          <h2 className="split-title">{title}</h2>
          <p className={`split-desc${compactDescription ? " compact" : ""}`}>
            {description}
          </p>
          {detail && <div className="split-detail">{detail}</div>}
        </div>
      </div>
      <div className={`feat-showcase-screen from-${imageFrom}`}>
        <img
          src={imageSrc}
          alt={imageAlt}
          loading="lazy"
          style={imageStyle}
        />
      </div>
    </Reveal>
  );
}
