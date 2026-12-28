// Moving over a drawing larger than the screen, with one finger or the mouse, two fingers or the wheel:
// the Map tab and the whole state of the Model tab. The drawing itself is moved by `moved`.
//
//   panAndZoom(view, { drawnSize, isControl, moved, tapped }) -> { position, moveTo, zoomAt }
//   view       the element that shows a part of the drawing
//   drawnSize  () => { w, h }, the size of the drawing at scale 1
//   isControl  (element) => whether a gesture that starts on it is left to it
//   moved      () => called each time `position` changed
//   tapped     (element) => called for a press that did not move
//   carried    optional, (element) => null, or { lift, moveBy, drop } for a thing of the drawing that a gesture
//              starting on it moves instead of the drawing: with a mouse at once, with a finger or a pen once it
//              rested on it for a moment (a swipe still moves the drawing). `moveBy(x, y)` is in the units of the
//              drawing, from where the gesture started.
//   position   { k: the scale, x, y: where the corner of the drawing stands in the view }
function panAndZoom(view, actions) {
  var LARGEST_SCALE = 2.6, SMALLEST_PINCHED_SCALE = 0.02, SMALLEST_PART_OF_FIT = 0.7, MOVE_THAT_IS_NO_TAP = 7, REST_BEFORE_CARRYING_MS = 250, GLIDE_MS = 320, SCALE_PER_WHEEL_STEP = 0.0016;
  var position = { k: 1, x: 0, y: 0 }, glide = 0, pointers = {}, press = null, moved = false, pinch = null;

  function moveTo(k, x, y, smooth) {
    cancelAnimationFrame(glide);
    if (!smooth) { position.k = k; position.x = x; position.y = y; actions.moved(); return; }
    var from = { k: position.k, x: position.x, y: position.y }, start = performance.now();
    (function step(now) {
      var time = Math.min(1, (now - start) / GLIDE_MS), way = time * (2 - time);
      position.k = from.k + (k - from.k) * way; position.x = from.x + (x - from.x) * way; position.y = from.y + (y - from.y) * way; actions.moved();
      if (time < 1) glide = requestAnimationFrame(step);
    })(start);
  }
  function zoomAt(factor, x, y, smooth) {
    var drawn = actions.drawnSize(), smallest = Math.min(view.clientWidth / drawn.w, view.clientHeight / drawn.h) * SMALLEST_PART_OF_FIT;
    var k = Math.max(smallest, Math.min(LARGEST_SCALE, position.k * factor));
    moveTo(k, x - (x - position.x) * k / position.k, y - (y - position.y) * k / position.k, smooth);
  }

  function startCarrying() { press.isCarrying = true; press.thing.lift(); }
  /** Ends the wait for a rest and lays down what is carried. */
  function letGo() {
    if (!press || !press.thing) return;
    clearTimeout(press.wait);
    if (press.isCarrying) press.thing.drop();
    press.thing = null; press.isCarrying = false;
  }

  view.addEventListener('pointerdown', function (e) {
    if (actions.isControl(e.target)) return;
    pointers[e.pointerId] = { x: e.clientX, y: e.clientY }; var ids = Object.keys(pointers); cancelAnimationFrame(glide);
    if (ids.length === 1) { press = { x: e.clientX, y: e.clientY, startX: position.x, startY: position.y, target: e.target }; moved = false;
      press.thing = (actions.carried && actions.carried(e.target)) || null;
      if (press.thing && e.pointerType !== 'mouse') press.wait = setTimeout(startCarrying, REST_BEFORE_CARRYING_MS);
      press.isMouse = e.pointerType === 'mouse';
    }
    if (ids.length === 2) {
      var one = pointers[ids[0]], other = pointers[ids[1]]; moved = true; letGo();
      pinch = { distance: Math.hypot(one.x - other.x, one.y - other.y), k: position.k, middleX: (one.x + other.x) / 2, middleY: (one.y + other.y) / 2, startX: position.x, startY: position.y };
    }
    try { view.setPointerCapture(e.pointerId); } catch (x) { /* not capturable */ }
  });
  view.addEventListener('pointermove', function (e) {
    if (!pointers[e.pointerId]) return; pointers[e.pointerId] = { x: e.clientX, y: e.clientY }; var ids = Object.keys(pointers), frame = view.getBoundingClientRect();
    if (ids.length >= 2 && pinch) {
      var one = pointers[ids[0]], other = pointers[ids[1]], middleX = (one.x + other.x) / 2, middleY = (one.y + other.y) / 2;
      var k = Math.max(SMALLEST_PINCHED_SCALE, Math.min(LARGEST_SCALE, pinch.k * Math.hypot(one.x - other.x, one.y - other.y) / pinch.distance));
      position.x = middleX - frame.left - (pinch.middleX - frame.left - pinch.startX) * k / pinch.k; position.y = middleY - frame.top - (pinch.middleY - frame.top - pinch.startY) * k / pinch.k;
      position.k = k; actions.moved();
    } else if (press) {
      var movedX = e.clientX - press.x, movedY = e.clientY - press.y; if (!moved && Math.hypot(movedX, movedY) < MOVE_THAT_IS_NO_TAP) return;
      moved = true;
      if (press.thing && press.isMouse && !press.isCarrying) startCarrying();
      if (press.isCarrying) { press.thing.moveBy(movedX / position.k, movedY / position.k); return; }
      letGo(); position.x = press.startX + movedX; position.y = press.startY + movedY; actions.moved();
    }
  });
  function lift(e) {
    if (!pointers[e.pointerId]) return; delete pointers[e.pointerId]; var left = Object.keys(pointers);
    if (!left.length) { letGo(); if (!moved && press) actions.tapped(press.target); press = null; pinch = null; }
    else if (left.length === 1) { var held = pointers[left[0]]; press = { x: held.x, y: held.y, startX: position.x, startY: position.y, target: view }; pinch = null; }
  }
  view.addEventListener('pointerup', lift); view.addEventListener('pointercancel', lift);
  view.addEventListener('wheel', function (e) {
    if (actions.isControl(e.target)) return;
    e.preventDefault(); var frame = view.getBoundingClientRect(); zoomAt(Math.exp(-e.deltaY * SCALE_PER_WHEEL_STEP), e.clientX - frame.left, e.clientY - frame.top, false);
  }, { passive: false });
  // A finger that rests on a thing to carry it asks for no menu.
  if (actions.carried) view.addEventListener('contextmenu', function (e) { e.preventDefault(); });
  return { position: position, moveTo: moveTo, zoomAt: zoomAt };
}
