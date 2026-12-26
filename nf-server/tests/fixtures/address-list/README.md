# Mainnet Bonsai address list fixtures

Captured on 2026-12-26. These are public Zcash blocks, not synthetic chains.

- `mainnet-3685000.bin` through `mainnet-3685010.bin`: the first eleven blocks after NU8
  activation, complete, returned by a Zakura 1.11.0 mainnet node's `getblock(height, 0)`.
- `list-3685010.txt` and `snapshot.json`: the list, its root and its totals. A separate
  implementation produced them from the same node. It reads blocks forwards with
  `zcash_primitives` and builds the root with the `bonsai-vote` crate of
  valargroup/voting-circuits#167.

Do not regenerate expected values from the code under test.
