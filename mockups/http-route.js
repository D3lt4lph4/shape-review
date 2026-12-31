// A route as the HTTP contract and the sheet of an element both write it: the method as a badge, then the address.
// Its look is in http-contract.html. build-review-app.py puts this code in the page.
function addHttpRoute(parent, route) {
  addElement(parent, 'span', 'hc-method' + (route.method === HttpMethod.Get ? '' : ' hc-changes'), route.method);
  addWordsThatWrap(addElement(parent, 'span', 'hc-address'), route.address.split(/(?<=.[/-])/));
}
