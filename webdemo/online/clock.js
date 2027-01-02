// The invented backups end at one moment, so the page's clock starts there and runs on from it.
(() => {
  const Real = Date;
  const by = Real.parse("{{NOW}}") - Real.now();
  const now = () => Real.now() + by;
  window.Date = class extends Real {
    constructor(...parts) { if (parts.length) super(...parts); else super(now()); }
    static now() { return now(); }
  };
})();
