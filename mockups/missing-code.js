// The code or the test that the model names and that is not there (graph format, "The model", `match`).
// The page has this code put in by build-review-app.py; node --test imports it.
var MissingCode = Object.freeze({ NoItem: 'noItem', NoFile: 'noFile' });

/** What is said beside a reference that leads nowhere, or null when it leads somewhere. */
function missingCodeText(match) {
  if (match === MissingCode.NoFile) return 'no such file';
  if (match === MissingCode.NoItem) return 'not in this file';
  return null;
}
export { MissingCode, missingCodeText };
