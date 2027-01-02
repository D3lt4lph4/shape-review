// The built page (review-app.html) started on a graph without a browser: just enough of a document for its bar of tabs,
// its findings, its call stacks, the drawings of the model and the sheet that tells what is selected. The map is not
// started. Every element has the width and the height given at the start, none unless asked for: what depends on
// the real size of a text is not tried.
import fs from 'node:fs';
import vm from 'node:vm';

class PageElement {
  constructor(tag, size) { this.tag = tag; this.children = []; this.dataset = {}; this.style = { setProperty() {} }; this.attributes = {}; this.className = ''; this.hidden = false; this.clientWidth = size.width; this.clientHeight = size.height; this.offsetWidth = size.width; this.offsetHeight = size.height; }
  /** Those of the attribute, which is what an element of an SVG has, else those of `className`. */
  get classNames() { return (this.attributes.class || this.className).split(' ').filter(Boolean); }
  get classList() {
    const setTo = (name, isOn) => { this.className = this.classNames.filter((other) => other !== name).concat(isOn ? [name] : []).join(' '); delete this.attributes.class; };
    return { add: (name) => setTo(name, true), remove: (name) => setTo(name, false), toggle: (name, isOn = !this.classNames.includes(name)) => setTo(name, isOn), contains: (name) => this.classNames.includes(name) };
  }
  get firstChild() { return this.children[0] || null; }
  get textContent() { return this.children.map((child) => (typeof child === 'string' ? child : child.textContent)).join(''); }
  set textContent(text) { this.children = text === '' ? [] : [String(text)]; }
  appendChild(child) { if (child instanceof PageElement) { if (child.parent) child.remove(); child.parent = this; } this.children.push(child); return child; }
  insertBefore(child, next) { if (child.parent) child.remove(); this.children.splice(next ? this.children.indexOf(next) : this.children.length, 0, child); child.parent = this; return child; }
  append(...children) { children.forEach((child) => this.appendChild(child)); }
  remove() { this.parent.children = this.parent.children.filter((child) => child !== this); this.parent = null; }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  addEventListener(eventName, listener) { this.listeners = { ...this.listeners, [eventName]: listener }; }
  getBoundingClientRect() { return { left: 0, top: 0, right: this.clientWidth, bottom: this.clientHeight, width: this.clientWidth, height: this.clientHeight }; }
  /** Knows a tag, a class, and an attribute of `data-`; and several of these with a comma between. */
  matches(selectorList) {
    return selectorList.split(', ').some((selector) => {
      if (selector.startsWith('.')) return this.classNames.includes(selector.slice(1));
      const dataAttribute = /^\[data-(\w+)\]$/.exec(selector);
      return dataAttribute ? this.dataset[dataAttribute[1]] !== undefined : this.tag === selector;
    });
  }
  closest(selector) { return this.matches(selector) ? this : this.parent ? this.parent.closest(selector) : null; }
  querySelectorAll(selector) { return this.inside().filter((element) => element.matches(selector)); }
  querySelector(selector) { return this.querySelectorAll(selector)[0] || null; }
  inside() { return this.children.flatMap((child) => (child instanceof PageElement ? [child, ...child.inside()] : [])); }
  /** Every element inside this one with the tag. */
  all(tag) { return this.inside().filter((element) => element.tag === tag); }
}

/**
 * Starts the page on a graph, at a computer's width where `isWide`, from an address that ends with `addressParameters`
 * (the call stacks are drawn and the address followed only once `finishLoading` is awaited). Gives the bar of tabs,
 * the findings, the stacks, the places of the drawings with the bar over them, the sheet, `select`, which goes to an
 * element as a finding does, and `show`, which starts the same page on another graph.
 *
 * The page's timers are held here and run by `finishLoading`, so that no test depends on how long the machine takes.
 */
export function startReviewPage(graph, size = { width: 0, height: 0 }, { isWide = false, addressParameters = '' } = {}) {
  const page = fs.readFileSync(new URL('../review-app.html', import.meta.url), 'utf8');
  const scripts = [...page.matchAll(/<script>\n([\s\S]*?)<\/script>/g)].map((found) => found[1]);
  const newElement = (tag) => new PageElement(tag, size), elementsById = new Map(), pane = newElement('div'), tabs = newElement('div');
  const elementWithId = (id) => { if (!elementsById.has(id)) elementsById.set(id, newElement('div')); return elementsById.get(id); };
  const document = {
    body: newElement('body'), getElementById: elementWithId, querySelector: (selector) => (selector === '.rv-tabs' ? tabs : pane),
    createElement: newElement, createElementNS: (_, tag) => newElement(tag), createTextNode: (text) => text,
  };
  const heldTimerCallbacks = [];
  const context = {
    document, console, URLSearchParams, setTimeout: (callback) => { heldTimerCallbacks.push(callback); }, performance, location: { search: addressParameters }, scrollY: 0, scrollTo() {}, addEventListener() {}, matchMedia: () => ({ matches: isWide }),
    requestAnimationFrame: () => 0, cancelAnimationFrame() {}, ResizeObserver: class { observe() {} },
  };
  context.window = context; vm.createContext(context);
  ['var RV = ', 'RV.startFindings = start', 'RV.startModels = start', 'RV.startCs = function'].forEach((words) => vm.runInContext(scripts.find((script) => script.includes(words)), context));
  const { RV } = context;
  RV.startMap = () => {}; RV.mapShown = () => {}; RV.trace = () => {};
  const show = (anyGraph) => RV.show(JSON.stringify(anyGraph), null, anyGraph);
  show(graph);
  // `setImmediate` comes after every promise callback that is waiting, among them the one that draws the call stacks.
  const finishLoading = async () => { await new Promise(setImmediate); heldTimerCallbacks.splice(0).forEach((callback) => callback()); };
  const offeredButtons = () => tabs.all('button').filter((button) => !button.hidden);
  return {
    tabs, tabNames: () => offeredButtons().map((button) => button.textContent), openTab: (name) => offeredButtons().find((button) => button.textContent === name).onclick(),
    shownTab: () => tabs.all('button').find((button) => button.attributes['aria-pressed'] === 'true').textContent, followLinkToTab: RV.tab,
    findings: elementWithId('fd'), stacks: elementWithId('cs'),modelPane: elementWithId('rv-md'), bar: elementWithId('mv-bar'), sheet: elementWithId('mv-sheet'), variables: elementWithId('mv-variables'), openedVariable: elementWithId('mv-variable'),
    full: elementWithId('mv-full'), contract: elementWithId('mv-contract'), processes: elementWithId('mv-processes'), rules: elementWithId('mv-rules'), select: RV.modelFocus, show, finishLoading,
  };
}
