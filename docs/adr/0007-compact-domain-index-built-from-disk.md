# A compact domain index built from copies on disk

The default blocklists hold about 300,000 domains, and two indexes exist during a reload. We store every domain once in a single byte array, with an open-addressing table of offsets into it, instead of a `HashSet<String>`. The cost of a lookup depends on the length of the name, not on the size of the lists.

Each source keeps a normalized copy in `DATA_DIR/blocklists`. The index is built from these copies and swapped in once complete.

## Consequences

- DNS starts from the copies without waiting for downloads, and a failed download leaves the previous copy in use.
- The index cannot be edited in place. Any change to a source rebuilds it.
- Downloads are parsed as a stream, never held in memory whole.
