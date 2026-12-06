"""Builds one self-contained review page: review-app.html with its data inlined, so that it opens
from static hosting (or a phone) with no network at all.

    python mockups/build-standalone.py [<data folder> | <merge request folder> | <graph file>] [<out file>]

- A data folder holding repos.json (from `shape sync`; default viewer/data): every enabled
  repository, each with its list of merge requests, every graph, and the map layout beside each
  (<id>.layout.json, from build-layouts.mjs). Written to mockups/review-standalone.html. Review
  state is then kept in the browser's localStorage.
- A folder holding index.json (from `shape mrs` or one repository of `shape sync`): that list
  only, without repositories. Written to mockups/review-standalone.html.
- A single graph file (from `shape snapshot` or `shape diff`), with <name>.layout.json beside it:
  no list, straight into the tabs. Written to mockups/<name>-standalone.html by default.

Run build-review-app.py and build-layouts.mjs first.
"""
import json, os, sys

NL = chr(10)
M = os.path.dirname(os.path.abspath(__file__))
src = sys.argv[1] if len(sys.argv) > 1 else os.path.join(M, '..', 'viewer', 'data')
single = os.path.isfile(src)
many = not single and os.path.isfile(os.path.join(src, 'repos.json'))
default_out = os.path.splitext(os.path.basename(src))[0] + '-standalone.html' if single else 'review-standalone.html'
out = sys.argv[2] if len(sys.argv) > 2 else os.path.join(M, default_out)
# Past this size the inlined graphs are slimmed (see slim) rather than merge requests dropped.
BUDGET = 12 * 1000 * 1000


def compact(value):
    """JSON without spaces, with `<` escaped so that no text can close the script element."""
    return json.dumps(value, ensure_ascii=False, separators=(',', ':')).replace('<', '\\u003c')


def slim(graph):
    """Drops what the pages can do without: field and method annotations, and the methods'
    summaries and signatures in classes the branch left unchanged."""
    for n in graph['nodes']:
        for f in n.get('fields', []):
            f.pop('annotations', None)
        for m in n.get('methods', []):
            m.pop('annotations', None)
            if n['status'] == 'unchanged':
                m.pop('summary', None)
                m.pop('signature', None)
    return graph


def load(path):
    return json.load(open(path, encoding='utf-8'))


def layout_of(graph_path):
    """The map layout beside a graph file, or None (the map then says how to make one)."""
    path = graph_path[:-len('.json')] + '.layout.json'
    if not os.path.isfile(path):
        print('note: no map layout for %s; run node mockups/build-layouts.mjs' % os.path.basename(graph_path))
        return None
    return load(path)


def element(id, value):
    return '<script type="application/json" id="' + id + '">' + compact(value) + '</script>' + NL


def listed(ix, folder):
    """The graphs of an index as (id, file): its merge requests, and the project on its target
    branch (id `project`, which no merge request can have) when it was built."""
    out = [(mr['id'], mr['graph']) for mr in ix['mrs']]
    project = ix.get('project')
    if project and os.path.isfile(os.path.join(folder, project['graph'])):
        out.append(('project', project['graph']))
    elif project:
        del ix['project']
    return out


if single:
    graphs = {'': load(src)}
    layouts = {'': layout_of(src)}
    index = None
elif many:
    # Every enabled repository; the local source paths stay out of a page meant to be passed around.
    repos = load(os.path.join(src, 'repos.json'))
    repos['repos'] = [dict((k, v) for k, v in r.items() if k != 'source') for r in repos['repos'] if r.get('enabled')]
    indexes, graphs, layouts = {}, {}, {}
    for r in repos['repos']:
        folder = os.path.join(src, r['folder'])
        if not os.path.isfile(os.path.join(folder, 'index.json')):
            print('note: %s has no index.json yet (never synced)' % r['name'])
            continue
        ix = indexes[r['folder']] = load(os.path.join(folder, 'index.json'))
        for id, graph in listed(ix, folder):
            graphs[r['folder'] + ':' + id] = load(os.path.join(folder, graph))
            layouts[r['folder'] + ':' + id] = layout_of(os.path.join(folder, graph))
else:
    index = load(os.path.join(src, 'index.json'))
    graphs = {id: load(os.path.join(src, graph)) for id, graph in listed(index, src)}
    layouts = {id: layout_of(os.path.join(src, graph)) for id, graph in listed(index, src)}


def page(graphs):
    app = open(os.path.join(M, 'review-app.html'), encoding='utf-8').read()
    if single:
        data = '<script>window.RV_DATA = { graph: true };</script>' + NL + element('rv-graph', graphs['']) + (element('rv-layout', layouts['']) if layouts[''] else '')
    elif many:
        data = '<script>window.RV_DATA = { repos: ' + compact(repos) + ', indexes: ' + compact(indexes) + ' };</script>' + NL
        data += ''.join(element('rv-g-' + i, g) + (element('rv-l-' + i, layouts[i]) if layouts[i] else '') for i, g in graphs.items())
    else:
        data = '<script>window.RV_DATA = { index: ' + compact(index) + ' };</script>' + NL
        data += ''.join(element('rv-g-' + i, g) + (element('rv-l-' + i, layouts[i]) if layouts[i] else '') for i, g in graphs.items())
    head, rest = app.split('<style>', 1)
    return head + data + '<style>' + rest


html = page(graphs)
slimmed = False
if len(html.encode('utf-8')) > BUDGET:
    html = page({i: slim(g) for i, g in graphs.items()})
    slimmed = True
# The page itself must not reach out (text inside the graphs, such as a link in a Javadoc, is only
# text). The SVG namespace is a name, not an address.
app = open(os.path.join(M, 'review-app.html'), encoding='utf-8').read().replace('http://www.w3.org/2000/svg', '')
for word in ('http://', 'https://', '@import', 'src=', '<link', 'url(http'):
    assert word not in app, 'external reference: ' + word
open(out, 'w', encoding='utf-8', newline=NL).write(html)
size = len(html.encode('utf-8'))
what = 'one graph' if single else '%d repositories, %d graphs' % (len(repos['repos']), len(graphs)) if many else '%d graphs' % len(graphs)
print('wrote %s: %s, %.2f MB%s' % (out, what, size / 1e6, ' (graphs slimmed)' if slimmed else ''))
