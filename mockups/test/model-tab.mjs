// The Model tab of the built page (review-app.html) started on a graph without a browser: just enough of a document
// for the sheet that tells what is selected. Nothing has a size here, so what depends on one is not tried.
import fs from 'node:fs';
import vm from 'node:vm';

class PageElement {
  constructor(tag) { this.tag = tag; this.children = []; this.dataset = {}; this.style = {}; this.className = ''; this.hidden = false; this.offsetHeight = 0; }
  get classList() { return { add() {}, remove() {}, toggle() {} }; }
  get textContent() { return this.children.map((child) => (typeof child === 'string' ? child : child.textContent)).join(''); }
  set textContent(text) { this.children = text === '' ? [] : [String(text)]; }
  appendChild(child) { this.children.push(child); return child; }
  append(...children) { this.children.push(...children); }
  setAttribute() {}
  querySelector() { return null; }
  querySelectorAll() { return []; }
  /** Every element inside this one with the tag. */
  all(tag) { return this.children.flatMap((child) => (child instanceof PageElement ? [...(child.tag === tag ? [child] : []), ...child.all(tag)] : [])); }
}

/** Starts the tab on a graph; gives its sheet and the way to select an element, as a finding does. */
export function startModelTab(graph) {
  const page = fs.readFileSync(new URL('../review-app.html', import.meta.url), 'utf8');
  const script = [...page.matchAll(/<script>\n([\s\S]*?)<\/script>/g)].map((found) => found[1]).find((text) => text.includes('RV.startModels = start'));
  const elementsById = new Map(), pane = new PageElement('div');
  const document = {
    getElementById: (id) => { if (!elementsById.has(id)) elementsById.set(id, new PageElement('div')); return elementsById.get(id); },
    querySelector: () => pane, createElement: (tag) => new PageElement(tag), createElementNS: (_, tag) => new PageElement(tag), createTextNode: (text) => text,
  };
  const window = { RV: {}, scrollTo() {}, scrollY: 0 };
  vm.runInNewContext(script, { window, document, console, ResizeObserver: class { observe() {} } });
  window.RV.startModels(graph);
  return { sheet: document.getElementById('mv-sheet'), select: window.RV.modelFocus };
}
