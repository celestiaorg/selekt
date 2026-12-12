export function Showcase({ image, alt }: { image: string; alt: string }) {
  const src = `images/${image}.png`;
  return (
    <a
      className="preview"
      href={src}
      target="_blank"
      rel="noopener"
      aria-label={`Open full-size image in a new tab. ${alt}`}
    >
      <img src={src} width="1392" height="912" alt={alt} />
    </a>
  );
}
