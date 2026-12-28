// Which kinds of link the whole state draws: node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LinkKind } from '../links-between-parts.js';
import { LINK_KIND_NAMES, linkKindsShownAtOpening, withLinkKindSwitched, linksOfShownKinds } from '../shown-link-kinds.js';

const links = [{ kind: LinkKind.Reference, label: 'factoryName' }, { kind: LinkKind.Match, label: 'label ~ labels' }];
const labelsOf = (shownLinkKinds) => linksOfShownKinds(links, shownLinkKinds).map((link) => link.label);

test('at opening the references are drawn and the matches are not', () => {
  assert.deepEqual(labelsOf(linkKindsShownAtOpening()), ['factoryName']);
});

test('a switch turns its kind on and off and leaves the other', () => {
  const both = withLinkKindSwitched(linkKindsShownAtOpening(), LinkKind.Match);
  assert.deepEqual(labelsOf(both), ['factoryName', 'label ~ labels']);
  assert.deepEqual(labelsOf(withLinkKindSwitched(both, LinkKind.Reference)), ['label ~ labels']);
  assert.deepEqual(labelsOf(withLinkKindSwitched(withLinkKindSwitched(both, LinkKind.Reference), LinkKind.Match)), []);
});

test('every kind of link has a name for its switch', () => {
  assert.ok(Object.values(LinkKind).every((linkKind) => LINK_KIND_NAMES[linkKind]));
});
