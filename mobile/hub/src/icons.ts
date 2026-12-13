const SVG_NS = "http://www.w3.org/2000/svg";

export function createSvg(paths: readonly string[]): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "2");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  for (const d of paths) {
    const p = document.createElementNS(SVG_NS, "path");
    p.setAttribute("d", d);
    svg.appendChild(p);
  }
  return svg;
}

export function createMoreIcon(): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "currentColor");
  svg.setAttribute("aria-hidden", "true");
  for (const cy of ["5", "12", "19"]) {
    const c = document.createElementNS(SVG_NS, "circle");
    c.setAttribute("cx", "12");
    c.setAttribute("cy", cy);
    c.setAttribute("r", "1.8");
    svg.appendChild(c);
  }
  return svg;
}

export function createLanIcon(): SVGSVGElement {
  return createSvg([
    "M16 16h6v6h-6z",
    "M2 16h6v6H2z",
    "M9 2h6v6H9z",
    "M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3",
    "M12 12V8",
  ]);
}

export function createGlobeIcon(): SVGSVGElement {
  return createSvg([
    "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20z",
    "M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20",
    "M2 12h20",
  ]);
}

export function createMonitorCloudIcon(): SVGSVGElement {
  return createSvg([
    "M4 5h16v11H4z",
    "M8 20h8",
    "M12 16v4",
    "M9.2 12.5h5.8a1.8 1.8 0 0 0 .2-3.6A2.6 2.6 0 0 0 10.1 8a2 2 0 0 0-.9 4.5z",
  ]);
}
