// The engine draws the list of a `<select>` outside the page, where no picture of a View has it (card MOE-1409). While one is open it is
// Chromium's own list inside the page (`appearance: base-select`), with the field as it was; closed, the page is as its author left it.
(() => {
  const MARK = "data-moe-list";
  const KEPT = ["font", "color", "background", "border", "border-radius", "box-shadow", "margin"];
  const opens = (e) => {
    const field = e.composedPath()[0]?.closest?.("select");
    if (!e.isTrusted || !field || field.multiple || field.size > 1 || field.disabled || field.hasAttribute(MARK)) return;
    if (e.type === "keydown" ? ![" ", "Enter", "ArrowDown", "ArrowUp"].includes(e.key) : e.button !== 0) return;
    const is = getComputedStyle(field);
    if (is.appearance === "base-select") return;
    const { offsetWidth: width, offsetHeight: height } = field;
    const native = is.appearance !== "none";
    const look = KEPT.map((name) => `${name}:${is.getPropertyValue(name)}!important;`).join("");
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(`
      select[${MARK}], select[${MARK}]::picker(select) { appearance: base-select !important }
      select[${MARK}] { ${look} box-sizing: border-box !important; width: ${width}px !important; height: ${height}px !important;
        min-height: 0 !important; align-items: center !important; padding: ${native ? "0 4px" : is.padding} !important }
      ${native ? "" : `select[${MARK}]::picker-icon { display: none }`}`);
    const root = field.getRootNode();
    root.adoptedStyleSheets = [...root.adoptedStyleSheets, sheet];
    field.setAttribute(MARK, "");
    const closes = () => {
      if (field.isConnected && field.matches(":open")) return requestAnimationFrame(closes);
      root.adoptedStyleSheets = root.adoptedStyleSheets.filter((s) => s !== sheet);
      field.removeAttribute(MARK);
    };
    // It opens once this event is over.
    setTimeout(closes, 100);
  };
  addEventListener("mousedown", opens, true);
  addEventListener("keydown", opens, true);
})();
