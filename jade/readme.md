- [] implement read without optimization
- [] create bench tool for any repo
- [] bench on linux codebase
- [] handle renames efficiently with tracking parent blob
- [] explore compression algorithms - size vs space tradeoff
- [] explore diff algorithms, including binary delta
- [] ability to switch delta algorithm
- [] ability to store large files
- [] explore zstd

### questions

> how do we switch up delta algorithm

we can do that either by making them part of the Pack, or part of the Delta

making it part of the pack is simpler, however, in that case, to switch algorithm, the newer blobs need to start with depth 1, which is acceptable.

making it part of the delta make it possible to switch up algorithm while taking advantage of the previous deltas, however with the additional complexity to store deltas.

> where do compression comes

in the storage layer. storage can decide to compress by default, while keeping *hot* blobs decompressed.

alternatively, storage can decide to not compress by default, and there can be a separate *sidecar*, running in parallel, that may decide to compress colder blobs.

we need to run a benchmark on read/write/compression/decompression time to have make better decision on this

> how to switch up compression algorithm

easy, we store the algorithm as a column with the blob

10110 01
10110 10

10110 00 x 10110 10

101101 0
101101 1

101101 0 x 101101 1

1011 011
1011 100

1011 000 x 1011 100

1 011111
1 100000

1 000000 x 1 100000

> Both Sqlar and Fossil stores these BLOBs in the last field of their relevant tables.

