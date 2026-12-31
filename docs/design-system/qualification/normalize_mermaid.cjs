#!/usr/bin/env node
"use strict";

// Qualified profile: Mermaid CLI 11.12.0 sequence diagrams with plain SVG text,
// rectilinear message lines and its standard userSpaceOnUse arrowhead. This is
// deliberately not a sanitizer for arbitrary SVG or every Mermaid notation.
const fs = require("node:fs/promises");
const path = require("node:path");
const puppeteer = require("puppeteer");

async function normalize(input, output) {
  const raw = await fs.readFile(input, "utf8");
  if (Buffer.byteLength(raw) > 8 * 1024 * 1024) throw Error("SVG exceeds size bound");
  if (/<!\s*(DOCTYPE|ENTITY)\b|<\?(?!xml\b)/i.test(raw)) throw Error("SVG declarations are unsupported");
  if (/<\s*(script|foreignObject|image|use|a|animate\w*|set)\b|\son\w+\s*=|(?:xlink:)?href\s*=/i.test(raw)) {
    throw Error("active content or references are unsupported");
  }
  if (/@import\b|url\(\s*["']?(?!#)[^)]/i.test(raw)) throw Error("external CSS resources are unsupported");
  const config = JSON.parse(await fs.readFile(path.join(__dirname, "puppeteer.json"), "utf8"));
  const browser = await puppeteer.launch({...config, headless: true});
  try {
    const page = await browser.newPage();
    await page.setJavaScriptEnabled(false);
    await page.setRequestInterception(true);
    page.on("request", request => request.abort());
    await page.setContent(raw, {waitUntil: "load", timeout: 30000});
    await page.evaluate(() => document.fonts.ready);
    const result = await page.evaluate(() => {
      const ns = "http://www.w3.org/2000/svg";
      const source = document.querySelector("svg");
      if (!source || source.getAttribute("aria-roledescription") !== "sequence") {
        throw Error("only the qualified Mermaid sequence profile is supported");
      }
      const shapes = {
        g: ["transform"], line: ["x1", "y1", "x2", "y2", "transform"],
        rect: ["x", "y", "width", "height", "rx", "ry", "transform"],
        path: ["d", "transform"], polygon: ["points", "transform"],
        polyline: ["points", "transform"], circle: ["cx", "cy", "r", "transform"],
        ellipse: ["cx", "cy", "rx", "ry", "transform"],
        text: ["x", "y", "dx", "dy", "transform"], tspan: ["x", "y", "dx", "dy"],
      };
      function el(name, attributes = {}) {
        const node = document.createElementNS(ns, name);
        for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, value);
        return node;
      }
      function paint(value) {
        if (value === "none" || value === "transparent") return value;
        const m = /^rgb\((\d+),\s*(\d+),\s*(\d+)\)$/.exec(value);
        if (!m) throw Error(`unsupported computed paint: ${value}`);
        return "#" + m.slice(1).map(n => Number(n).toString(16).padStart(2, "0")).join("").toUpperCase();
      }
      function copyStyle(from, to) {
        const css = getComputedStyle(from);
        for (const property of ["filter", "clipPath", "mask", "animationName"]) {
          if (css[property] && css[property] !== "none") throw Error(`unsupported visible effect: ${property}`);
        }
        if (css.fontStyle !== "normal") throw Error("italic text needs separate qualification");
        for (const property of ["fill", "stroke"]) to.setAttribute(property, paint(css[property]));
        for (const [property, attribute] of Object.entries({
          strokeWidth: "stroke-width", strokeLinecap: "stroke-linecap", strokeLinejoin: "stroke-linejoin",
          opacity: "opacity", fillOpacity: "fill-opacity", strokeOpacity: "stroke-opacity",
        })) to.setAttribute(attribute, css[property].replaceAll("px", ""));
        if (css.strokeDasharray !== "none") to.setAttribute("stroke-dasharray", css.strokeDasharray.replaceAll("px", ""));
        if (from.localName === "text" || from.localName === "tspan") {
          for (const [property, attribute] of Object.entries({fontFamily: "font-family", fontSize: "font-size", fontWeight: "font-weight", textAnchor: "text-anchor", dominantBaseline: "dominant-baseline"})) {
            to.setAttribute(attribute, css[property]);
          }
        }
      }
      function arrow(line, parent) {
        const start = line.getAttribute("marker-start");
        if (start && start !== "none") throw Error("start markers need separate qualification");
        const ref = line.getAttribute("marker-end");
        if (!ref || ref === "none") return;
        const match = /^url\(#([A-Za-z0-9_-]+)\)$/.exec(ref);
        const marker = match && source.querySelector(`[id="${match[1]}"]`);
        if (!marker || marker.localName !== "marker" || marker.getAttribute("markerUnits") !== "userSpaceOnUse" || marker.hasAttribute("viewBox") || !["auto", "auto-start-reverse"].includes(marker.getAttribute("orient"))) {
          throw Error("unsupported marker profile");
        }
        if (marker.children.length !== 1 || marker.firstElementChild.localName !== "path" || marker.firstElementChild.getAttribute("d") !== "M -1 0 L 10 5 L 0 10 z") {
          throw Error("unsupported arrowhead geometry");
        }
        const x1 = Number(line.getAttribute("x1")), y1 = Number(line.getAttribute("y1"));
        const x2 = Number(line.getAttribute("x2")), y2 = Number(line.getAttribute("y2"));
        if (![x1, y1, x2, y2].every(Number.isFinite) || y1 !== y2 || x1 === x2) throw Error("message must be horizontal");
        const refX = Number(marker.getAttribute("refX")), refY = Number(marker.getAttribute("refY"));
        if (refX !== 7.9 || refY !== 5) throw Error("unsupported marker reference point");
        const group = el("g", {transform: `translate(${x2} ${y2}) rotate(${x2 > x1 ? 0 : 180}) translate(${-refX} ${-refY})`});
        const head = el("path", {d: marker.firstElementChild.getAttribute("d")});
        copyStyle(marker.firstElementChild, head);
        group.append(head);
        parent.append(group);
      }
      function visit(from, parent) {
        if (from.nodeType === Node.TEXT_NODE) { parent.append(document.createTextNode(from.data)); return; }
        if (from.nodeType !== Node.ELEMENT_NODE) return;
        const tag = from.localName;
        if (from.namespaceURI !== ns) throw Error("unexpected namespace");
        if (["defs", "style", "title", "desc"].includes(tag)) return;
        if (!(tag in shapes)) throw Error(`unsupported visible element: ${tag}`);
        const css = getComputedStyle(from);
        if (css.display === "none" || css.visibility === "hidden") return;
        // Message and alt-guard labels may cross unrelated lifelines in
        // Mermaid's native output. Add a passive canvas backplate behind those
        // labels; preserve their exact text and all message/actor geometry.
        if (tag === "text" && (from.classList.contains("messageText") || from.classList.contains("loopText"))) {
          const box = from.getBBox();
          parent.append(el("rect", {x: box.x-3, y: box.y-2, width: box.width+6, height: box.height+4, fill: "#FFFFFF"}));
        }
        const to = el(tag);
        for (const attribute of shapes[tag]) if (from.hasAttribute(attribute)) to.setAttribute(attribute, from.getAttribute(attribute));
        copyStyle(from, to);
        for (const child of from.childNodes) visit(child, to);
        parent.append(to);
        if (from.hasAttribute("marker-end") || from.hasAttribute("marker-start")) {
          if (tag !== "line") throw Error("markers on non-line geometry need separate qualification");
          arrow(from, parent);
        }
      }
      const output = el("svg", {width: source.getAttribute("width"), height: source.getAttribute("height"), viewBox: source.getAttribute("viewBox"), role: "img", "aria-labelledby": "review-title review-desc"});
      const title = el("title", {id: "review-title"});
      title.textContent = "When does source validation request review or repair?";
      const desc = el("desc", {id: "review-desc"});
      desc.textContent = "Synthetic sequence. Candidate submits source to Validator. Passing checks request independent Reviewer action; failed checks request repair. Both outcomes are recorded by Audit. Source validation does not establish live readiness. Horizontal arrows are messages; vertical lines are actor lifelines. Dashed return requests repair.";
      output.append(title, desc);
      const [x, y, width, height] = source.getAttribute("viewBox").split(/\s+/);
      output.append(el("rect", {x, y, width, height, fill: "#FFFFFF"}));
      for (const child of source.childNodes) visit(child, output);
      return new XMLSerializer().serializeToString(output) + "\n";
    });
    await fs.writeFile(output, result, "utf8");
  } finally {
    await browser.close();
  }
}

if (require.main === module) {
  if (process.argv.length !== 4) { console.error("usage: normalize_mermaid.cjs INPUT.svg OUTPUT.svg"); process.exitCode = 2; }
  else normalize(process.argv[2], process.argv[3]).catch(error => { console.error(error.message); process.exitCode = 1; });
}
module.exports = {normalize};
