# Node graphs

A `*.graph.json` describes an asset as nodes: mesh, placement and material are its outputs, computed
again when an input changes, so every step stays editable. Edit it with graph_run (a list of commands,
all or none) and look with graph_inspect (numbers and a picture; `node` shows one node). Node types and
their inputs: topic `nodes`, or a node's name.

{ "format": "bhippi-graph", "version": 1, "seed": 0,
  "nodes": [ { "id": "ground", "kind": "plane", "params": { "size": 10 }, "pos": [0, 0] } ],
  "links": [ { "from": "ground.geometry", "to": "out.geometry" } ],
  "exposed": [], "output": "out" }

Commands (`node.socket` names a link's end):
  { op: graph_add_node, kind, id?, pos? }      { op: graph_remove_node, node }
  { op: graph_connect, from, to }              { op: graph_disconnect, to }
  { op: graph_set_param, node, input, value }  value null goes back to the default
  { op: graph_expose_param, node, input, name }
  { op: graph_move_node, node, pos }           { op: graph_set_output, node }
  { op: graph_set_seed, seed }                 one number varies everything random

Units are metres, Y is up. Colours are linear RGBA, 0 to 1. Image paths start at the project's root.

Work in this order: large forms (plane or terrain, subdivide, displace), small stones, then big stones
(scatter, randomize, instance; keep paths clear with a mask), then material (color_ramp, material,
layer), then foliage (scatter with slope_max and height limits; instance of cross_quads).
`recipe: ground` and `recipe: terrain` in graph_run start from a finished example.
A layer stack is a chain of `layer` nodes: base at the bottom, each layer's fill and mask linked in.
