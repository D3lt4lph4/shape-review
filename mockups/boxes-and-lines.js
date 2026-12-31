// Boxes of a drawing that are measured first and then put where a layout says, and the lines between them: as the
// HTTP contract (http-contract.html) and the rules of a model (model-rules.html) are both drawn. The boxes of one
// column are a Map(id -> element), and the places a layout gives them a Map(the same id -> { x, y, width }).
// The page has this code put in by build-review-app.py.
function setWidths(boxes, width) { boxes.forEach(function (box) { box.style.width = width + 'px'; }); }
function heightsOf(boxes) { return new Map(Array.from(boxes, function (idAndBox) { return [idAndBox[0], idAndBox[1].offsetHeight]; })); }
function setPlace(box, place) { box.style.left = place.x + 'px'; box.style.top = place.y + 'px'; box.style.width = place.width + 'px'; }
function setPlaces(boxes, places) { places.forEach(function (place, id) { setPlace(boxes.get(id), place); }); }

function addSvgElement(parent, tag, className) {
  var element = document.createElementNS('http://www.w3.org/2000/svg', tag); if (className) element.setAttribute('class', className);
  parent.appendChild(element); return element;
}
/** One line made of stretches, each [from, to] with points [x, y]. */
function addLine(svg, className, stretches) {
  var line = addSvgElement(svg, 'path', className);
  line.setAttribute('d', stretches.map(function (stretch) { return 'M' + stretch[0].join(' ') + ' L' + stretch[1].join(' '); }).join(' '));
  return line;
}
