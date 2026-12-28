// Which kinds of link the whole state draws between its parts (the lines that say "holds" are its tree and always
// stay): the two switches in the bar of the Model tab, each with a sample of its line and its name.
// The page has this code put in by build-review-app.py; node --test imports it.
import { LinkKind } from './links-between-parts.js';

var LINK_KIND_NAMES = Object.freeze({ [LinkKind.Reference]: 'references', [LinkKind.Match]: 'matches' });

/** The references; matches are many, and are asked for. */
function linkKindsShownAtOpening() { return new Set([LinkKind.Reference]); }

/** The kinds shown once the switch of one of them was pressed. */
function withLinkKindSwitched(shownLinkKinds, linkKind) {
  var kindsAfter = new Set(shownLinkKinds);
  if (!kindsAfter.delete(linkKind)) kindsAfter.add(linkKind);
  return kindsAfter;
}

function linksOfShownKinds(links, shownLinkKinds) { return links.filter(function (link) { return shownLinkKinds.has(link.kind); }); }
export { LINK_KIND_NAMES, linkKindsShownAtOpening, withLinkKindSwitched, linksOfShownKinds };
