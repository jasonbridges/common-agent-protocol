#!/usr/bin/env node
"use strict";
// Produce individual full/800px images and text-bound observations. This is
// inspection support; a passing JSON result is not a manual visual review.
const fs = require("node:fs/promises");
const path = require("node:path");
const puppeteer = require("puppeteer");

async function files(root) {
  let result = [];
  for (const entry of await fs.readdir(root, {withFileTypes: true})) {
    const p = path.join(root, entry.name);
    if (entry.isDirectory()) result = result.concat(await files(p));
    else if (entry.name.endsWith(".svg")) result.push(p);
  }
  return result.sort();
}
async function main() {
  const [source, destination] = process.argv.slice(2);
  if (!source || !destination) throw Error("usage: inspect.cjs EXPORT_DIRECTORY QA_DIRECTORY");
  await fs.mkdir(destination, {recursive: true});
  const config = JSON.parse(await fs.readFile(path.join(__dirname, "puppeteer.json"), "utf8"));
  const browser = await puppeteer.launch({...config, headless: true});
  const observations = [];
  try {
    const page = await browser.newPage();
    await page.setRequestInterception(true);
    page.on("request", request => request.abort());
    for (const file of await files(source)) {
      const svg = await fs.readFile(file, "utf8");
      await page.setContent(`<html><body style="margin:0">${svg}</body></html>`, {waitUntil: "load"});
      await page.evaluate(() => document.fonts.ready);
      const intrinsic = await page.$eval("svg", node => ({width: node.hasAttribute("width") ? node.width.baseVal.value : node.viewBox.baseVal.width, ratio: node.viewBox.baseVal.height / node.viewBox.baseVal.width}));
      for (const [label, requested] of [["full", Math.ceil(intrinsic.width)], ["800px", 800]]) {
        const width = Math.ceil(requested), height = Math.ceil(requested * intrinsic.ratio);
        await page.setViewport({width, height, deviceScaleFactor: 1});
        await page.setContent(`<html><body style="margin:0">${svg}</body></html>`, {waitUntil: "load"});
        await page.evaluate(() => document.fonts.ready);
        await page.$eval("svg", (node, width) => { node.setAttribute("width", width); node.setAttribute("height", "auto"); node.style.width = `${width}px`; node.style.height = "auto"; node.style.display = "block"; }, width);
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
        const checks = await page.$eval("svg", root => {
          const r = root.getBoundingClientRect();
          const text = [...root.querySelectorAll("text")].filter(n => n.textContent.trim()).map(n => {
            const b = n.getBoundingClientRect();
            return {text: n.textContent, x: b.x-r.x, y: b.y-r.y, width: b.width, height: b.height, font: getComputedStyle(n).fontSize};
          });
          return {width: r.width, height: r.height, text, clipped: text.filter(b => b.x < -1 || b.y < -1 || b.x+b.width > r.width+1 || b.y+b.height > r.height+1)};
        });
        const name = path.relative(source, file).replaceAll(path.sep, "-").replace(/\.svg$/, `-${label}.png`);
        await page.screenshot({path: path.join(destination, name), clip: {x: 0, y: 0, width, height}});
        observations.push({figure: path.relative(source, file), scale: label, image: name, ...checks});
      }
    }
    await fs.writeFile(path.join(destination, "text-bounds.json"), JSON.stringify(observations, null, 2)+"\n");
    console.log(`${observations.length} individual views; ${observations.reduce((n,o)=>n+o.text.length,0)} text bounds; ${observations.reduce((n,o)=>n+o.clipped.length,0)} clipping observations`);
  } finally { await browser.close(); }
}
main().catch(error => {console.error(error.message); process.exitCode = 1;});
