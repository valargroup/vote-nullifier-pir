# Mainnet Ironwood verification fixtures

Captured on 2026-09-10. These are public Zcash blocks, not synthetic chains.

- `mainnet-3428143.bin` through `mainnet-3428150.bin`: complete serialized blocks
  returned by archival zcashd `getblock(hash, 0)` on
  `roman-zcashd-compat-mainnet`, accessed through authenticated SSH.
- `mainnet-3428143.json` and `mainnet-3428150.json`: heights, displayed block
  hashes, ordered transaction IDs, and transaction Merkle roots returned by that
  node's `getblock(hash, 1)`. The latter also records independently obtained
  Ironwood nullifier bytes and Orchard action count from `zec.rocks` `GetBlock`.
- `snapshot.json`: expected roots and all 43 nullifier occurrences obtained by
  the pre-change release binary's compact sync against `https://zec.rocks:443`,
  from activation through height 3,428,150 in a fresh directory. Nullifier hex is
  canonical field-byte order; block hashes and txids use RPC display order.

The ending hash was cross-checked using `getblockhash(3428150)` on a separate
mainnet node. Roots were independently reproduced by the new raw-block verifier
using live archival RPC. See [the validation record](../../../../docs/verify-root.md).

Do not regenerate expected values from the code under test. When replacing
fixtures, record their source and independently derive transaction IDs, pool
contents, and roots. These fixtures cover the first eight Ironwood blocks only;
they do not represent validation of every later upgrade or a current-tip snapshot.

## NU9 Ironwood JoinSplit fixtures

The two `*-key-switch.bin` transactions come from
[Ztreamer's wallet fixtures](https://github.com/zcashlabs/ztreamer/tree/ac6f1a8591c59b784797d6b252d34b5203bd0e4d/crates/chain/src/parser/v7/fixtures)
with 1,690-byte payloads and shortened proof bytes. The Ironwood transaction
contains one 10-input JoinSplit. The Orchard transaction contains two and
also spends Orchard notes, which must stay out of the Ironwood tree.

The signed `payment-2x2.bin` and `payment-5x5.bin` transactions are unchanged
from [Zakura's NU9 payment fixtures](https://github.com/zakura-core/zakura/tree/98df9cb79f96dd6c38147d3b9caf1e891e9a796d/crates/zakura-chain/src/transaction/v7/tests).
Each input is paired with an output. The compact transactions carry two
or five nullifiers in field 9 and none in field 13.

To reproduce each `.pb` in the linked Ztreamer revision's `ztreamer-chain` parser tests,
deserialize the transaction with Zakura for its txid, call
`parse_transaction(raw, tx.hash(), 0)`, and convert the result with
`crate::protobuf::transaction`. Encode a default protobuf `CompactBlock` with
height 3428150 and that single transaction in `vtx` using Prost.

The test adds each transaction separately to a copy of the final historical
block and recomputes its Merkle root and header hash. These synthetic tips
exercise transaction effects and root agreement only. They are not mined
blocks or evidence of proof validity.
