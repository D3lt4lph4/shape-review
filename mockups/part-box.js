// The box of a variable or of a part, as the class diagram of one variable and the whole state both draw it; the
// HTTP contract draws its actors and its elements with it as well, and the drawing of the rules its rules.
// Its look is in variable-parts.html.
var MultiplicitySign = Object.freeze({ one: '1', optional: '0..1', many: '*' });

function addElement(parent, tag, className, text) { var element = document.createElement(tag); if (className) element.className = className; if (text != null) element.textContent = text; parent.appendChild(element); return element; }

/**
 * A box with the name, how a variable keeps it where one does (kept-part.js), and how far it is verified. Its heading
 * is the button that a keyboard reaches; a tap anywhere on it calls `tapped`.
 */
function addPartBox(parent, element, className, tapped) {
  var box = addElement(parent, 'div', 'vp-box ' + className + ' ' + element.status), heading = addElement(box, 'button', 'vp-heading');
  if (element.cover === Cover.Declared) box.classList.add('vp-declared');
  addName(addElement(heading, 'span', 'vp-name'), element.name);
  if (element.keptAs) addName(addElement(heading, 'span', 'vp-kept-as'), element.keptAs);
  if (element.cover) addElement(heading, 'span', 'vp-cover', element.cover);
  box.dataset.element = element.id; if (tapped) box.onclick = function () { tapped(element.id); };
  return box;
}
/** A name that goes on the next line between two of its words, where a small box cannot hold it. */
function addName(parent, name) { addWordsThatWrap(parent, name.split(/(?<=[a-z])(?=[A-Z])|(?<=_)/)); }
/** Words written one against the other, where a line may end between two of them. */
function addWordsThatWrap(parent, words) {
  words.forEach(function (word, index) { if (index) addElement(parent, 'wbr'); parent.appendChild(document.createTextNode(word)); });
}
function addFieldLine(parent, field) {
  var line = addElement(parent, 'div', 'vp-field', field.name + ' : '); addElement(line, 'span', 'vp-set', setInSigns(field.set));
}
/** How many of a part its holder has, or null for exactly one: what a line says when nothing stands on it. */
function multiplicityText(multiplicities) {
  if (multiplicities.length === 1 && multiplicities[0] === 'one') return null;
  return multiplicities.map(function (multiplicity) { return MultiplicitySign[multiplicity]; }).join(', ');
}
