// The links from an action or a rule to the variables that the page follows (graph format, "The model").
// The page has this code put in by build-review-app.py; node --test imports it.
var ModelLinkKind = Object.freeze({ Changes: 'changes', Reads: 'reads' });
export { ModelLinkKind };
