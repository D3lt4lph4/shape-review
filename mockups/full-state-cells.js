// Which cell of a grid each box of the whole state stands in. Each variable is one block of cells: its box, with the
// part it holds beside it when there is only one, the parts that one holds in the rows under them, and so on. The box
// of a variable that keeps one part is that part (kept-part.js). The blocks are packed so that the grid is as low as
// the columns given allow.
//
// A box tree is { id, multiplicity, partsUnder: [box tree] }; a cell is { id, row, column }.



function boxCount(boxTree) { return 1 + boxTree.partsUnder.reduce((count, held) => count + boxCount(held), 0); }

/** The part a variable holds alone stands beside it, so that both share the top row of the block. */
function hasRootBeside(variableTree, columnCount) { return variableTree.partsUnder.length === 1 && columnCount > 1; }

/**
 * Places the parts that one box holds from `row` down, in `columnCount` columns from `column`; returns the row after
 * the last. When one row is enough, it starts under the holder or as near as it can.
 */
function placePartsHeld(partsHeld, { row, column, columnCount, holderColumn }, cells) {
  const withoutParts = partsHeld.filter((held) => !held.partsUnder.length), withParts = partsHeld.filter((held) => held.partsUnder.length);
  // Those that hold others come last: what they hold stands in the next row, with no other box between.
  const flowing = withParts.length === 1 ? withoutParts.concat(withParts) : withoutParts;
  const isOneRow = flowing.length <= columnCount && withParts.length <= 1, firstColumn = isOneRow ? Math.min(holderColumn, column + columnCount - flowing.length) : column;
  flowing.forEach((held, index) => cells.push({ id: held.id, row: row + Math.floor(index / columnCount), column: firstColumn + index % columnCount }));
  const rowAfter = row + Math.ceil(flowing.length / columnCount);
  if (withParts.length === 1) return placePartsHeld(withParts[0].partsUnder, { row: rowAfter, column, columnCount, holderColumn: cells.find((cell) => cell.id === withParts[0].id).column }, cells);
  return packInShelves(withParts, columnCount, { smallestWidth: () => 1, rowCount: rowCountOfHolder }).reduce((shelfRow, shelf) => {
    let nextColumn = column;
    const lastRows = shelf.map(({ packed, width }) => {
      const firstColumn = nextColumn; nextColumn += width;
      return placeHolder(packed, { row: shelfRow, column: firstColumn, columnCount: width }, cells);
    });
    return Math.max(...lastRows);
  }, rowAfter);
}
function placeHolder(holder, { row, column, columnCount }, cells) {
  cells.push({ id: holder.id, row, column });
  return placePartsHeld(holder.partsUnder, { row: row + 1, column, columnCount, holderColumn: column }, cells);
}
function rowCountOfHolder(holder, columnCount) { return placeHolder(holder, { row: 0, column: 0, columnCount }, []); }

function placeVariable(variableTree, { row, column, columnCount }, cells) {
  if (!hasRootBeside(variableTree, columnCount)) return placeHolder(variableTree, { row, column, columnCount }, cells);
  const [root] = variableTree.partsUnder;
  cells.push({ id: variableTree.id, row, column }, { id: root.id, row, column: column + 1 });
  return placePartsHeld(root.partsUnder, { row: row + 1, column, columnCount, holderColumn: column + 1 }, cells);
}
function rowCountOfVariable(variableTree, columnCount) { return placeVariable(variableTree, { row: 0, column: 0, columnCount }, []); }

/** Columns for each of the things on one shelf: every one its smallest width, then more to the highest while that lowers it. */
function shareColumns(thingsOnShelf, columnCount, { smallestWidth, rowCount }) {
  const shelf = thingsOnShelf.map((packed) => ({ packed, width: Math.min(columnCount, smallestWidth(packed)) }));
  let columnsLeft = columnCount - shelf.reduce((sum, { width }) => sum + width, 0);
  if (columnsLeft < 0) return null;
  while (columnsLeft > 0) {
    const highest = shelf.reduce((one, other) => (rowCount(other.packed, other.width) > rowCount(one.packed, one.width) ? other : one));
    const rowsNow = rowCount(highest.packed, highest.width);
    let added = 1;
    while (added <= columnsLeft && rowCount(highest.packed, highest.width + added) >= rowsNow) added += 1;
    if (added > columnsLeft) break;
    highest.width += added; columnsLeft -= added;
  }
  return shelf;
}

/** The things in their order, cut into shelves so that the rows add up to the fewest: [[{ packed, width }]]. */
function packInShelves(things, columnCount, measures) {
  const best = [{ rows: 0, shelves: [] }];
  for (let end = 1; end <= things.length; end++) {
    for (let start = end - 1; start >= 0; start--) {
      const shelf = shareColumns(things.slice(start, end), columnCount, measures); if (!shelf) break;
      const rows = best[start].rows + Math.max(...shelf.map(({ packed, width }) => measures.rowCount(packed, width)));
      if (!best[end] || rows < best[end].rows) best[end] = { rows, shelves: best[start].shelves.concat([shelf]) };
    }
  }
  return best[things.length].shelves;
}

/**
 * The cells of the whole state in at most `columnCount` columns: { cells, blocks, shelfRows, columnCount, rowCount }.
 * A block is the rectangle of cells of one variable; `shelfRows` are the rows where a shelf of blocks starts.
 */
function cellsOfFullState(variableTrees, columnCount) {
  const largestFirst = variableTrees.map((variableTree, index) => ({ variableTree, index }))
    .sort((one, other) => boxCount(other.variableTree) - boxCount(one.variableTree) || one.index - other.index).map(({ variableTree }) => variableTree);
  const smallestWidth = (variableTree) => (variableTree.partsUnder.length === 1 ? 2 : 1);
  const cells = [], blocks = [], shelfRows = [];
  let row = 0;
  packInShelves(largestFirst, columnCount, { smallestWidth, rowCount: rowCountOfVariable }).forEach((shelf) => {
    let column = 0, rowAfterShelf = row;
    shelfRows.push(row);
    shelf.forEach(({ packed, width }) => {
      const firstCell = cells.length, rowAfter = placeVariable(packed, { row, column, columnCount: width }, cells);
      const columnAfter = 1 + Math.max(...cells.slice(firstCell).map((cell) => cell.column));
      blocks.push({ id: packed.id, row, column, rowAfter, columnAfter });
      column += width; rowAfterShelf = Math.max(rowAfterShelf, rowAfter);
    });
    row = rowAfterShelf;
  });
  return { cells, blocks, shelfRows, columnCount: Math.max(0, ...blocks.map((block) => block.columnAfter)), rowCount: row };
}
export { cellsOfFullState };
