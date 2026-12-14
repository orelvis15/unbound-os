Copias sin cambios de Launcher3 (Apache-2.0), del árbol de Android 17 de
GrapheneOS que compila Unbound OS (`packages/apps/Launcher3`, commit
`e3be6e904c587478030223d378af71462b85306b`):

- `search/StringMatcherUtility.java`
- `util/LabelComparator.java`
- `util/IntArray.java` y la anotación que usa, `util/Thunk.java`

La referencia de APP-5 las usa tal cual para ordenar y buscar, así que el
lanzador en Compose se comporta como Launcher3 y sirve de oráculo para el de
Rust (`rust/apps/launcher`).
