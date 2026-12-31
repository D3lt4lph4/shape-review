// The Model tab of the built page (review-app.html) started on a graph without a browser: just enough of a document
// for the sheet that tells what is selected, and for the drawings of the HTTP contract and of the rules. Every element has the width
// and the height given at the start, none unless asked for: what depends on the real size of a text is not tried.
import fs from 'node:fs';
import vm from 'node:vm';

class PageElement {
  constructor(tag, size) { this.tag = tag; this.children = []; this.dataset = {}; this.style = {}; this.attributes = {}; this.className = ''; this.hidden = false; this.clientWidth = size.width; this.offsetHeight = size.height; }
  /** Those of the attribute, which is what an element of an SVG has, else those of `className`. */
  get classNames() { return (this.attributes.class || this.className).split(' ').filter(Boolean); }
  get classList() {
    const setTo = (name, isOn) => { this.className = this.classNames.filter((other) => other !== name).concat(isOn ? [name] : []).join(' '); delete this.attributes.class; };
    return { add: (name) => setTo(name, true), remove: (name) => setTo(name, false), toggle: (name, isOn = !this.classNames.includes(name)) => setTo(name, isOn) };
  }
  get firstChild() { return this.children[0] || null; }
  get textContent() { return this.children.map((child) => (typeof child === 'string' ? child : child.textContent)).join(''); }
  set textContent(text) { this.children = text === '' ? [] : [String(text)]; }
  appendChild(child) { this.children.push(child); if (child instanceof PageElement) child.parent = this; return child; }
  insertBefore(child, next) { this.children.splice(next ? this.children.indexOf(next) : this.children.length, 0, child); child.parent = this; return child; }
  append(...children) { this.children.push(...children); }
  remove() { this.parent.children = this.parent.children.filter((child) => child !== this); }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  /** Knows two selectors: a class, and [data-element]. */
  querySelectorAll(selector) {
    const isWanted = selector === '[data-element]' ? (element) => element.dataset.element !== undefined : (element) => element.classNames.includes(selector.slice(1));
    return this.inside().filter(isWanted);
  }
  querySelector(selector) { return this.querySelectorAll(selector)[0] || null; }
  inside() { return this.children.flatMap((child) => (child instanceof PageElement ? [child, ...child.inside()] : [])); }
  /** Every element inside this one with the tag. */
  all(tag) { return this.inside().filter((element) => element.tag === tag); }
}

/** Starts the tab on a graph; gives its bar, its sheet, the places of the contract and of the rules, and the way to select an element, as a finding does. */
export function startModelTab(graph, size = { width: 0, height: 0 }) {
  const page = fs.readFileSync(new URL('../review-app.html', import.meta.url), 'utf8');
  const script = [...page.matchAll(/<script>\n([\s\S]*?)<\/script>/g)].map((found) => found[1]).find((text) => text.includes('RV.startModels = start'));
  const newElement = (tag) => new PageElement(tag, size), elementsById = new Map(), pane = newElement('div');
  const document = {
    getElementById: (id) => { if (!elementsById.has(id)) elementsById.set(id, newElement('div')); return elementsById.get(id); },
    querySelector: () => pane, createElement: newElement, createElementNS: (_, tag) => newElement(tag), createTextNode: (text) => text,
  };
  const window = { RV: {}, scrollTo() {}, scrollY: 0 };
  vm.runInNewContext(script, { window, document, console, ResizeObserver: class { observe() {} } });
  window.RV.startModels(graph);
  return { bar: document.getElementById('mv-bar'), sheet: document.getElementById('mv-sheet'), contract: document.getElementById('mv-contract'), rules: document.getElementById('mv-rules'), select: window.RV.modelFocus };
}
