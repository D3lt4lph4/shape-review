// Where the boxes of the whole state that were moved by hand stand: kept while one model is shown, whatever the
// layout works out for the others, until "Fit" drops them.
// The page has this code put in by build-review-app.py; node --test imports it.
function movedBoxPlaces() {
  var placesByBoxId = new Map();
  return {
    moveTo: function (boxId, x, y) { placesByBoxId.set(boxId, { x: x, y: y }); },
    hasAny: function () { return placesByBoxId.size > 0; },
    forgetAll: function () { placesByBoxId.clear(); },
    /** The boxes of a drawing where they stand: those moved by hand at their place, with `isMoved`. */
    applyTo: function (boxes) {
      return boxes.map(function (box) {
        var place = placesByBoxId.get(box.id);
        return place ? Object.assign({}, box, { x: place.x, y: place.y, isMoved: true }) : box;
      });
    },
  };
}
export { movedBoxPlaces };
