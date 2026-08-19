export function Showcase() {
  return (
    <section className="showcase">
      <div className="container">
        <div className="showcase-wrapper">
          <div className="showcase-frame">
            <img
              src="/images/hero-screenshot.png"
              alt="Selekt app with SQL editor querying customer revenue, data grid showing results sorted by revenue, sidebar with tables, views, and functions"
              loading="eager"
            />
          </div>
          <div className="showcase-glow" />
        </div>
      </div>
    </section>
  );
}
